use super::one_shot::OneShot;
use super::session::{Executor, Fly, Session};
use chrono::Local;
use serde_json::{Value, json};
use shiomi::error::Error;
use shiomi::flight::{Pilot, response::Delta};
use shiomi::program::launch::Environment;
use shiomi::program::{
    Binding, Program,
    content::{Content, Element},
    launch::{Burn, Landing, Launch},
};
use shiomi::protocol::StopReason;
use shiomi::store::{Mismatch, Opened};
use shiomi::tool::{Grant, Outcome, ToolCall, ToolResult};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

pub(super) struct Mock(Sender<(Value, String)>, shiomi::app::Shiomi);

pub(super) fn test_app() -> shiomi::app::Shiomi {
    let home = std::env::temp_dir().join(format!("shiomi-mock-{}", std::process::id()));
    shiomi::app::Shiomi::open(home, vec![]).unwrap()
}

impl Fly for Mock {
    fn app(&self) -> shiomi::app::Shiomi {
        self.1.clone()
    }
    fn binding(&self) -> Binding {
        program().binding.unwrap()
    }
    fn fly<T: Pilot>(
        &self,
        program: &Program,
        directive: String,
        environment: Environment,
        reasoning: shiomi::request::Reasoning,
        pilot: &T,
    ) -> Result<Launch, Error> {
        self.0.send((json!(program.launches), directive.clone())).unwrap();
        let mut launch = launch(&directive);
        launch.environment = environment;
        launch.reasoning = reasoning;
        match directive.as_str() {
            "ground" => return Err(Error::Protocol("grounded".into())),
            "fail" | "abort" => {
                pilot.telemetry(Delta::Text("半截".into()));
                if directive == "fail" {
                    return Ok(launch.land(Landing::Failed("断流".into())));
                }
                let start = Instant::now();
                while !pilot.aborted() {
                    assert!(start.elapsed() < Duration::from_secs(3));
                    std::thread::yield_now();
                }
                return Ok(launch.land(Landing::Aborted));
            }
            _ => {}
        }
        pilot.telemetry(Delta::Model("served".into()));
        pilot.telemetry(Delta::Reasoning("思考".into()));
        pilot.telemetry(Delta::Text("答".into()));
        pilot.telemetry(Delta::Text("案".into()));
        launch.trajectory.push(Burn {
            served: Some("served".into()),
            output: vec![thought("思考", "sig"), text("答案")],
            stop: StopReason::Stop,
            results: vec![],
        });
        Ok(launch.land(Landing::Stop))
    }
}

fn launch(directive: &str) -> Launch {
    Launch {
        reasoning: Default::default(),
        environment: test_app().environment().unwrap(),
        model: "requested".into(),
        directive: directive.into(),
        launched: Local::now(),
        trajectory: vec![],
        landing: None,
    }
}

fn thought(s: &str, sig: &str) -> Element {
    Element {
        content: Content::Reasoning(s.into()),
        echo: Some(json!(sig)),
    }
}
fn text(s: &str) -> Element {
    Element {
        content: Content::Text(s.into()),
        echo: None,
    }
}

pub(super) fn program() -> Program {
    Program::new(Binding {
        provider: "v".into(),
        model: "m".into(),
        protocol: "p".into(),
    })
}

pub(super) fn session(opened: Opened) -> (Session<Mock>, Receiver<(Value, String)>) {
    session_with_app(opened, test_app())
}

pub(super) fn session_with_app(opened: Opened, app: shiomi::app::Shiomi) -> (Session<Mock>, Receiver<(Value, String)>) {
    let (tx, rx) = mpsc::channel();
    (Session::open(opened, Executor::ready(Mock(tx, app))).unwrap(), rx)
}

fn finish(s: &mut Session<Mock>) {
    while s.busy() {
        s.next_delta(true).unwrap();
    }
}

#[test]
fn binding_an_empty_session_preserves_workspace_and_guards_other_states() {
    use shiomi::app::Policy;
    use shiomi::request::Reasoning;

    let app = test_app();
    let (tx, _rx) = mpsc::channel();
    let fly = || Mock(tx.clone(), app.clone());
    let mut session = Session::unselected(app.clone(), Some("找不到默认预设".into())).unwrap();
    let cwd = std::env::temp_dir();
    session.set_cwd(&cwd).unwrap();
    session.overrides.insert("get_time".into(), Policy::Allow);
    assert!(json!(session.program()).get("binding").is_none());
    assert!(session.send("问".into(), None).unwrap_err().to_string().contains("找不到默认预设"));
    assert!(!session.busy());

    session.bind(fly(), Reasoning::Max).unwrap();
    assert!(session.model_issue().is_none());
    assert_eq!(json!(session.program())["binding"], json!(fly().binding()));
    assert_eq!(session.environment().cwd, cwd);
    assert_eq!(session.overrides["get_time"], Policy::Allow);

    session.send("问".into(), None).unwrap();
    assert_eq!(session.bind(fly(), Reasoning::None).unwrap_err().to_string(), "响应尚未结束");
    finish(&mut session);
    assert_eq!(session.program().launches[0].reasoning, Reasoning::Max);
    assert_eq!(
        session.bind(fly(), Reasoning::None).unwrap_err().to_string(),
        "已有历史的会话不能切换模型"
    );

    let mut read_only = Session::open(
        Opened::ReadOnly(
            program(),
            Mismatch::Model {
                stored: "old".into(),
                current: "new".into(),
            },
        ),
        Executor::ready(fly()),
    )
    .unwrap();
    assert_eq!(read_only.bind(fly(), Reasoning::None).unwrap_err().to_string(), "会话只读");
}

#[test]
fn only_landed_history_reaches_the_next_flight() {
    let (mut s, rx) = session(Opened::Live(program()));
    s.send("ground".into(), None).unwrap();
    assert!(s.next_delta(true).is_err());
    assert!(!s.busy());
    assert!(s.program().launches.is_empty());
    for (input, replace) in [("fail", None), ("abort", Some(0))] {
        s.send(input.into(), replace).unwrap();
        assert!(matches!(s.next_delta(true).unwrap(),Some(Delta::Text(t)) if t=="半截"));
        assert!(s.send("busy".into(), Some(0)).is_err());
        assert!(s.edit_text(0, 0, 0, "busy".into()).is_err());
        if input == "abort" {
            s.abort();
        }
        finish(&mut s);
        if input == "fail" {
            assert!(matches!(s.program().launches[0].landing, Some((Landing::Failed(_), _))));
            assert!(s.send("继续".into(), None).is_err());
            assert!(!s.busy());
        }
    }
    let history = &s.program().launches;
    assert_eq!(history.len(), 1);
    assert!(matches!(history[0].landing, Some((Landing::Aborted, _))));
    assert!(history.iter().all(|l| l.trajectory.is_empty()));
    s.send("继续".into(), None).unwrap();
    finish(&mut s);
    let (seen, _) = rx.try_iter().last().unwrap();
    assert_eq!(seen, json!(s.program().launches[..1]));
    assert!(!seen.to_string().contains("半截"));
}

#[test]
fn model_stop_reasons_allow_follow_up() {
    for landing in [Landing::Stop, Landing::Length, Landing::ContentFilter] {
        let mut p = program();
        p.launches.push(launch("原文").land(landing));
        let (mut s, rx) = session(Opened::Live(p));
        s.send("继续".into(), None).unwrap();
        finish(&mut s);
        assert_eq!(rx.try_recv().unwrap().1, "继续");
    }
}

#[test]
fn directive_replaces_exactly_one_suffix() {
    let (mut s, rx) = session(Opened::Live(program()));
    for input in ["首轮", "旧", "后续"] {
        s.send(input.into(), None).unwrap();
        finish(&mut s);
    }
    let first = json!(s.program().launches[..1]);
    assert!(s.send("".into(), Some(1)).is_err());
    assert!(s.send("越界".into(), Some(3)).is_err());
    assert_eq!(s.program().launches.len(), 3);
    s.send("改".into(), Some(1)).unwrap();
    assert_eq!(json!(s.program().launches), first);
    finish(&mut s);
    assert_eq!(rx.try_iter().last().unwrap(), (first, "改".into()));
    assert_eq!(s.program().launches.len(), 2);
    assert_eq!(s.program().launches[1].directive, "改");
}

#[test]
fn read_only_rejects_all_changes() {
    let mut p = program();
    p.launches.push(launch("原文").land(Landing::Stop));
    let (mut s, rx) = session(Opened::ReadOnly(
        p,
        Mismatch::Model {
            stored: "a".into(),
            current: "b".into(),
        },
    ));
    assert!(s.send("新".into(), None).is_err());
    assert!(s.send("改".into(), Some(0)).is_err());
    assert!(s.edit_text(0, 0, 0, "改".into()).is_err());
    assert_eq!(s.program().launches[0].directive, "原文");
    assert!(rx.try_recv().is_err());
}

#[test]
fn one_shot_streams_and_reports_failed_landings() {
    let (s, _rx) = session(Opened::Live(program()));
    let mut shell = OneShot::new(s);
    let mut out = vec![];
    shell.respond("问".into(), &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[90m思考\x1b[0m\n\n答案\n");
    let mut out = vec![];
    let err = shell.respond("fail".into(), &mut out).unwrap_err();
    assert_eq!(err.to_string(), "断流");
    assert_eq!(out, "半截\n".as_bytes());
}

#[test]
fn editing_after_a_call_keeps_its_reasoning_and_signatures() {
    let mut p = program();
    let mut l = launch("检查端口");
    let call = ToolCall {
        identity: "local-1".into(),
        id: Some("remote-1".into()),
        name: "read_file".into(),
        description: None,
        arguments: "{}".into(),
    };
    let result = ToolResult::new(
        &call,
        Outcome::Executed {
            grant: Grant::Asked,
            success: true,
            detail: "8080".into(),
        },
    );
    let tool = Element {
        content: Content::ToolCall(call),
        echo: Some(json!("c")),
    };
    let saved_tool = json!(tool);
    let saved_result = json!(result);
    l.trajectory.push(Burn {
        output: vec![thought("A", "a"), text("我查下配置"), thought("B", "b"), tool, text("待读取")],
        results: vec![result],
        stop: StopReason::Length,
        served: Some("served".into()),
    });
    l.trajectory.push(Burn {
        output: vec![text("后续回答")],
        results: vec![],
        stop: StopReason::Stop,
        served: None,
    });
    p.launches.push(l.land(Landing::Length));
    p.launches.push(launch("后续问题").land(Landing::Stop));
    let (mut s, rx) = session(Opened::Live(p));
    let before = json!(s.program());
    for i in [0, 2, 3, 5] {
        assert!(s.edit_text(0, 0, i, "非法".into()).is_err());
        assert_eq!(json!(s.program()), before);
    }
    s.edit_text(0, 0, 4, "已查到".into()).unwrap();
    assert!(!s.busy());
    assert!(rx.try_recv().is_err());
    let history = &s.program().launches;
    assert_eq!(history.len(), 1);
    assert!(matches!(history[0].landing, Some((Landing::Stop, _))));
    assert_eq!(history[0].trajectory.len(), 1);
    let burn = &history[0].trajectory[0];
    assert_eq!(burn.stop, StopReason::Length);
    assert_eq!(
        json!(burn.output),
        json!([thought("A", "a"), text("我查下配置"), thought("B", "b"), saved_tool, text("已查到")])
    );
    assert_eq!(json!(burn.results), json!([saved_result]));
    let revised = json!(history);
    s.send("继续".into(), None).unwrap();
    finish(&mut s);
    assert_eq!(rx.try_recv().unwrap(), (revised, "继续".into()));

    s.edit_text(0, 0, 1, "我查下日志".into()).unwrap();
    let burn = &s.program().launches[0].trajectory[0];
    assert_eq!(
        json!(burn.output),
        json!([thought("A", "a"), text("我查下日志"), thought("B", "b"), saved_tool, text("已查到")])
    );
    assert_eq!(json!(burn.results), json!([saved_result]));
}

#[test]
fn editing_keeps_adjacent_reasoning_and_signatures_in_the_next_request() {
    let mut p = program();
    let mut l = launch("选择");
    l.trajectory.push(Burn {
        output: vec![
            thought("前文", "a"),
            text("选项"),
            thought("我想", "b"),
            thought("看 A", "c"),
            text("看 A"),
        ],
        results: vec![],
        stop: StopReason::Stop,
        served: None,
    });
    p.launches.push(l.land(Landing::Stop));
    let (mut s, rx) = session(Opened::Live(p));
    s.edit_text(0, 0, 4, "看 B".into()).unwrap();
    s.send("继续".into(), None).unwrap();
    finish(&mut s);
    let (seen, _) = rx.try_recv().unwrap();
    assert_eq!(
        seen[0]["trajectory"][0]["output"],
        json!([
            thought("前文", "a"),
            text("选项"),
            thought("我想", "b"),
            thought("看 A", "c"),
            text("看 B")
        ])
    );
}

pub(super) mod http;

// A relay blocked in recv() cannot observe the abort flag until its sender is dropped.
#[test]
fn dropping_an_interactive_session_wakes_the_reviewer() {
    use shiomi::app::{
        Shiomi,
        approval::{Batch, Review},
    };
    struct Waiting(Sender<()>);
    impl Fly for Waiting {
        fn app(&self) -> Shiomi {
            test_app()
        }
        fn binding(&self) -> Binding {
            program().binding.unwrap()
        }
        fn fly<T: Pilot>(
            &self,
            _: &Program,
            directive: String,
            _environment: Environment,
            _reasoning: shiomi::request::Reasoning,
            pilot: &T,
        ) -> Result<Launch, Error> {
            let item = Review {
                call: ToolCall {
                    identity: "a".into(),
                    id: None,
                    name: "ping".into(),
                    arguments: "{}".into(),
                    description: None,
                },
                failure: None,
                choice: None,
            };
            assert!(pilot.approve(Batch::new(self.app(), vec![item]))?.is_none());
            assert!(pilot.aborted());
            self.0.send(()).unwrap();
            Ok(launch(&directive).land(Landing::Aborted))
        }
    }
    let (tx, rx) = mpsc::channel();
    let mut session = Session::open(Opened::Live(program()), Executor::ready(Waiting(tx))).unwrap();
    session.interactive = true;
    session.send("test".into(), None).unwrap();
    session.next_delta(true).unwrap();
    assert!(session.batch().is_some());
    drop(session);
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
}

#[test]
fn cwd_is_session_local_and_retry_takes_a_fresh_snapshot() {
    let app = test_app();
    let (tx, _rx) = mpsc::channel();
    let mut first = Session::open(Opened::Live(program()), Executor::ready(Mock(tx.clone(), app.clone()))).unwrap();
    let second = Session::open(Opened::Live(program()), Executor::ready(Mock(tx, app.clone()))).unwrap();
    let original = std::env::current_dir().unwrap();
    let home = app.home().unwrap();
    assert!(first.set_cwd(&home.join("missing")).is_err());
    assert_eq!(first.environment(), second.environment());
    first.send("原文".into(), None).unwrap();
    while first.busy() {
        first.next_delta(true).unwrap();
    }
    assert_eq!(first.program().launches[0].environment.cwd, home);
    first.set_cwd(&std::env::temp_dir()).unwrap();
    first.send("原文".into(), Some(0)).unwrap();
    assert!(first.set_cwd(&original).is_err());
    while first.busy() {
        first.next_delta(true).unwrap();
    }
    assert_eq!(first.program().launches.len(), 1);
    assert_eq!(first.program().launches[0].environment.cwd, std::env::temp_dir());
    assert_eq!(first.environment().home, home);
    assert_eq!(second.environment().cwd, home);
    assert_eq!(std::env::current_dir().unwrap(), original);
}
