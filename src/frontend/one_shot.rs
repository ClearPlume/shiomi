use super::session::{Fly, Session};
use shiomi::error::Error;
use shiomi::flight::response::Delta;
use shiomi::program::launch::Landing;
use std::io::{self, IsTerminal, Write};

pub struct OneShot<F> {
    session: Session<F>,
}

impl<F: Fly> OneShot<F> {
    pub fn new(session: Session<F>) -> Self {
        Self { session }
    }

    pub fn run(mut self) -> Result<(), Error> {
        if let Some(reason) = self.session.model_issue() {
            return Err(Error::Session(reason.to_owned()));
        }
        let stdin = io::stdin();
        if stdin.is_terminal() {
            let send = if cfg!(windows) { "Ctrl+Z，再按 Enter" } else { "Ctrl+D" };
            eprintln!("可输入多行。Enter 换行，在空行按 {send} 发送。");
        }
        self.respond(io::read_to_string(stdin)?, io::stdout().lock())
    }

    pub(super) fn respond(&mut self, question: String, mut out: impl Write) -> Result<(), Error> {
        self.session.send(question, None)?;
        let mut thinking = None;
        while self.session.busy() {
            let Some(delta) = self.session.next_delta(true)? else { continue };
            if matches!(&delta, Delta::Reasoning(text) if text.is_empty()) {
                continue;
            }
            let is_reasoning = matches!(delta, Delta::Reasoning(_));
            if !matches!(delta, Delta::Text(_) | Delta::Reasoning(_) | Delta::ToolCall { .. }) {
                continue;
            }
            if thinking.replace(is_reasoning).is_some_and(|prev| prev != is_reasoning) {
                write!(out, "\n\n")?;
            }
            match delta {
                Delta::Reasoning(text) => write!(out, "\x1b[90m{text}\x1b[0m")?,
                Delta::Text(text) => write!(out, "{text}")?,
                Delta::ToolCall { call, .. } => writeln!(out, "[{}]", call.name)?,
                _ => unreachable!(),
            }
            out.flush()?;
        }
        writeln!(out)?;
        let launch = self.session.program().launches.last();
        match launch.and_then(|l| l.landing.as_ref()).map(|(state, _)| state) {
            Some(Landing::Failed(reason)) => Err(Error::Session(reason.clone())),
            Some(Landing::Aborted) => Err(Error::Session("响应已中止".into())),
            Some(Landing::Length) => {
                if launch.is_some_and(|l| {
                    l.trajectory.len() == shiomi::flight::MAX_BURNS && l.trajectory.last().is_some_and(|burn| !burn.results.is_empty())
                }) {
                    eprintln!("本轮执行已达上限（20 步），等待下一步指示。");
                } else {
                    eprintln!("达到长度限制");
                }
                Ok(())
            }
            Some(Landing::ContentFilter) => {
                eprintln!("内容被过滤");
                Ok(())
            }
            Some(Landing::Stop) => Ok(()),
            None => Err(Error::Session("未收到结束状态".into())),
        }
    }
}
