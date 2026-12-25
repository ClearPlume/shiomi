use super::relay::{Approval, Event, Flight, Relay};
use shiomi::app::{Policy, Shiomi, approval::Batch};
use shiomi::engine::Engine;
use shiomi::error::Error;
use shiomi::flight::Pilot;
use shiomi::flight::response::Delta;
use shiomi::program::content::Content;
use shiomi::program::launch::Environment;
use shiomi::program::launch::{Landing, Launch};
use shiomi::program::{Binding, Program};
use shiomi::request::Reasoning;
use shiomi::store::{Mismatch, Opened};
use std::collections::BTreeMap;
use std::sync::{Arc, mpsc::TryRecvError};

pub struct Session<F> {
    environment: Environment,
    reasoning: Reasoning,
    program: Arc<Program>,
    read_only: Option<Mismatch>,
    executor: Executor<F>,
    flight: Option<Flight>,
    pub(super) overrides: BTreeMap<String, Policy>,
    approval: Option<Approval>,
    pub(super) interactive: bool,
}

pub(super) enum Executor<F> {
    Unselected { app: Shiomi, reason: String },
    Ready(Arc<F>),
}

impl<F: Fly> Executor<F> {
    pub(super) fn ready(fly: F) -> Self {
        Self::Ready(Arc::new(fly))
    }

    fn app(&self) -> Shiomi {
        match self {
            Self::Unselected { app, .. } => app.clone(),
            Self::Ready(fly) => fly.app(),
        }
    }
}

pub trait Fly: Send + Sync + 'static {
    fn from_engine(_engine: Engine, _app: Shiomi) -> Result<Self, Error>
    where
        Self: Sized,
    {
        Err(Error::Session("当前执行器不支持选择模型".into()))
    }

    fn app(&self) -> Shiomi;
    fn binding(&self) -> Binding;
    fn fly<T: Pilot>(
        &self,
        program: &Program,
        directive: String,
        environment: Environment,
        reasoning: Reasoning,
        pilot: &T,
    ) -> Result<Launch, Error>;
}

impl<F: Fly> Session<F> {
    pub(super) fn open(opened: Opened, executor: Executor<F>) -> Result<Self, Error> {
        let (program, read_only) = match opened {
            Opened::Live(program) => (program, None),
            Opened::ReadOnly(program, mismatch) => (program, Some(mismatch)),
        };

        Ok(Self {
            environment: executor.app().environment()?,
            reasoning: Reasoning::Default,
            program: Arc::new(program),
            read_only,
            executor,
            flight: None,
            overrides: BTreeMap::new(),
            approval: None,
            interactive: false,
        })
    }

    pub fn unselected(app: Shiomi, reason: Option<String>) -> Result<Self, Error> {
        let executor = Executor::Unselected {
            app,
            reason: reason.unwrap_or_else(|| "尚未选择模型".into()),
        };
        Self::open(Opened::Live(Program::default()), executor)
    }

    pub(super) fn check_selection(&mut self) -> Result<(), Error> {
        self.editable()?;
        if !self.program.launches.is_empty() {
            return Err(Error::Session("已有历史的会话不能切换模型".into()));
        }
        Ok(())
    }

    pub fn select(&mut self, engine: Engine, reasoning: Reasoning) -> Result<(), Error> {
        self.check_selection()?;
        let fly = F::from_engine(engine, self.app())?;
        self.bind(fly, reasoning)
    }

    pub(super) fn bind(&mut self, fly: F, reasoning: Reasoning) -> Result<(), Error> {
        self.check_selection()?;
        let binding = fly.binding();
        self.set_reasoning(reasoning)?;
        // set_reasoning checked that the Session has exclusive access to the history.
        Arc::get_mut(&mut self.program).unwrap().binding = Some(binding);
        self.executor = Executor::ready(fly);
        Ok(())
    }

    pub fn model_issue(&self) -> Option<&str> {
        match &self.executor {
            Executor::Unselected { reason, .. } => Some(reason),
            Executor::Ready(_) => None,
        }
    }

    pub fn environment(&self) -> &Environment {
        &self.environment
    }

    pub fn reasoning(&self) -> Reasoning {
        self.reasoning
    }

    pub fn set_reasoning(&mut self, reasoning: Reasoning) -> Result<(), Error> {
        self.editable()?;
        self.reasoning = reasoning;
        Ok(())
    }

    pub fn set_cwd(&mut self, path: &std::path::Path) -> Result<(), Error> {
        self.editable()?;
        let cwd = std::path::absolute(path)?;
        if !cwd.is_dir() {
            return Err(Error::Session(format!("工作目录不存在或不可访问: {}", cwd.display())));
        }
        self.environment.cwd = cwd;
        Ok(())
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }

    pub fn read_only(&self) -> bool {
        self.read_only.is_some()
    }

    pub fn app(&self) -> Shiomi {
        self.executor.app()
    }
    pub fn aborted(&self) -> bool {
        self.flight.as_ref().is_some_and(Flight::aborted)
    }
    pub fn batch(&self) -> Option<&Batch> {
        self.approval.as_ref().map(|a| &a.batch)
    }
    pub fn batch_mut(&mut self) -> Option<&mut Batch> {
        self.approval.as_mut().map(|a| &mut a.batch)
    }

    pub fn submit(&mut self) -> bool {
        let Some(verdicts) = self.batch().and_then(Batch::verdicts) else {
            return false;
        };
        let approval = self.approval.take().unwrap();
        self.overrides = approval.batch.overrides;
        let _ = approval.reply.send(Ok(Some(verdicts)));
        true
    }

    pub fn abort(&mut self) {
        if let Some(flight) = &self.flight {
            flight.abort();
            self.approval = None;
        }
    }

    fn editable(&mut self) -> Result<&mut Program, Error> {
        if self.read_only() {
            return Err(Error::Session("会话只读".into()));
        }
        if self.busy() {
            return Err(Error::Session("响应尚未结束".into()));
        }
        Arc::get_mut(&mut self.program).ok_or_else(|| Error::Session("历史仍在使用中".into()))
    }

    pub fn send(&mut self, directive: String, replace: Option<usize>) -> Result<(), Error> {
        let fly = match &self.executor {
            Executor::Unselected { reason, .. } => return Err(Error::Session(reason.clone())),
            Executor::Ready(fly) => fly.clone(),
        };
        let program = self.editable()?;
        if directive.is_empty() {
            return Err(Error::Session("输入为空".into()));
        }
        if let Some(index) = replace {
            if index >= program.launches.len() {
                return Err(Error::Session("找不到该轮输入".into()));
            }
            program.launches.truncate(index);
        } else if matches!(program.launches.last().and_then(|l| l.landing.as_ref()), Some((Landing::Failed(_), _))) {
            return Err(Error::Session("上一轮请求失败，请先重试或编辑历史".into()));
        }
        let (relay, flight) = Relay::channel();
        let environment = self.environment.clone();
        let reasoning = self.reasoning;
        let program = self.program.clone();
        std::thread::spawn(move || {
            let result = fly.fly(&program, directive, environment, reasoning, &relay);
            // Release the history before the terminal event authorizes a commit.
            drop(program);
            relay.finish(result);
        });
        self.flight = Some(flight);
        Ok(())
    }

    /// OneShot waits for output, while the TUI polls between keyboard events.
    pub fn next_delta(&mut self, wait: bool) -> Result<Option<Delta>, Error> {
        let Some(flight) = &self.flight else { return Ok(None) };
        let event = if wait {
            flight.events.recv().ok()
        } else {
            match flight.events.try_recv() {
                Ok(event) => Some(event),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => None,
            }
        };
        match event {
            Some(Event::Delta(delta)) => Ok(Some(delta)),
            Some(Event::Approval(mut approval)) => {
                if !flight.aborted() {
                    approval.batch.overrides.clone_from(&self.overrides);
                    self.approval = Some(approval);
                    if !self.submit() && !self.interactive {
                        let approval = self.approval.take().unwrap();
                        let pending = approval
                            .batch
                            .items
                            .iter()
                            .filter(|item| approval.batch.pending(item))
                            .map(|item| item.call.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = approval
                            .reply
                            .send(Err(Error::Session(format!("无法审批 {pending}，当前没有可用的交互输入，整批未执行"))));
                    }
                }
                Ok(None)
            }
            terminal => {
                self.flight = None;
                match terminal {
                    Some(Event::Landed(launch)) if launch.landing.is_some() => {
                        self.editable()?.launches.push(launch);
                        Ok(None)
                    }
                    Some(Event::Grounded(error)) => Err(error),
                    _ => Err(Error::Session("执行结束但未收到落定的 Launch".into())),
                }
            }
        }
    }

    pub fn edit_text(&mut self, turn: usize, burn: usize, element: usize, text: String) -> Result<(), Error> {
        let launches = &mut self.editable()?.launches;
        let invalid = || Error::Session("请选择模型正文".into());
        let launch = launches.get_mut(turn).ok_or_else(invalid)?;
        let edited = launch.trajectory.get_mut(burn).ok_or_else(invalid)?;
        let Some(Content::Text(current)) = edited.output.get_mut(element).map(|e| &mut e.content) else {
            return Err(invalid());
        };
        *current = text;
        edited.output.truncate(element + 1);
        edited.results.retain(|result| {
            edited
                .output
                .iter()
                .any(|element| matches!(&element.content, Content::ToolCall(call) if call.identity == result.identity))
        });
        launch.trajectory.truncate(burn + 1);
        launch.landing = Some((Landing::Stop, chrono::Local::now()));
        launches.truncate(turn + 1);
        Ok(())
    }
}
