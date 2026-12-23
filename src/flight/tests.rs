use super::*;
use crate::protocol::{Chunk, Extracted, Piece, PieceKind::*};
use crate::tool::ToolSpec;
use serde::Serialize;
use serde_json::json;
use std::cell::RefCell;

struct Script;

impl Protocol for Script {
    const NAME: &'static str = "script";
    type Cursor = ();
    type Request<R: Serialize> = ();

    fn request<'a, R: Serialize>(_: &str, _: R, _: &str, _: &[ToolSpec], _: impl IntoIterator<Item = &'a Launch>) {
        unreachable!()
    }

    fn tool_identify(id: Option<&String>, _: &String) -> String {
        format!("local-{}", id.unwrap())
    }

    fn extract(_: &mut (), line: &str) -> Result<Extracted, Error> {
        let call = |id: &str| ToolCallStart {
            id: Some(id.into()),
            name: "read_file".into(),
        };
        let pieces = match line {
            "think" => vec![(0, Reasoning("需要先".into()))],
            "signed" => vec![(0, Reasoning("读取文件".into())), (0, Echo(json!("signature")))],
            "say" => vec![(1, Text("我来检查。".into()))],
            "both" => vec![(1, Text("我来检查。".into())), (2, call("a"))],
            "open" => vec![(2, ToolCallDelta(r#"{"path":"#.into()))],
            "close" => vec![(2, ToolCallDelta(r#""a.txt"}"#.into()))],
            "third" => vec![(4, call("c")), (4, ToolCallDelta(r#"{"path":"c.txt"}"#.into()))],
            "other" => vec![(3, call("b")), (3, ToolCallDelta("{}".into()))],
            "echo" => vec![(0, Echo(json!("signature")))],
            "conflict" => vec![(1, Reasoning("x".into()))],
            "stop" => return Ok(Extracted::End(StopReason::Stop)),
            "length" => return Ok(Extracted::End(StopReason::Length)),
            "filter" => return Ok(Extracted::End(StopReason::ContentFilter)),
            _ => panic!("unexpected test input {line}"),
        };
        Ok(Extracted::Chunk(Chunk {
            model: Some("served".into()),
            pieces: pieces.into_iter().map(|(index, kind)| Piece { index, kind }).collect(),
        }))
    }
}

fn response(script: &str) -> Response<Script> {
    let data: String = script.split_whitespace().map(|token| format!("data: {token}\n\n")).collect();
    sse(data)
}

fn sse<P: Protocol>(data: String) -> Response<P> {
    let body = ureq::Body::builder().data(data);
    Response::new(StreamBody::new(BufReader::new(body.into_reader())))
}

#[derive(Default)]
struct Recorder {
    events: RefCell<Vec<Delta>>,
    cancel_after_first: bool,
}

impl Pilot for Recorder {
    fn approve(&self, _: Batch) -> Result<Option<Vec<Verdict>>, Error> {
        panic!("unexpected approval request")
    }

    fn telemetry(&self, delta: Delta) {
        self.events.borrow_mut().push(delta);
    }

    fn aborted(&self) -> bool {
        self.cancel_after_first && !self.events.borrow().is_empty()
    }
}

fn launch() -> Launch {
    Launch {
        reasoning: Default::default(),
        environment: Environment {
            home: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
        },
        model: "requested".into(),
        directive: "检查文件".into(),
        launched: Local::now(),
        trajectory: vec![],
        landing: None,
    }
}

fn single<P: Protocol>(turn: Launch, first: Result<Response<P>, Error>, pilot: &impl Pilot) -> Result<Launch, Error> {
    let mut first = Some(first);
    run_launch(&Shiomi::default(), turn, pilot, |_| {
        first.take().unwrap_or_else(|| Ok(sse("data: stop\n".into())))
    })
}

fn run(script: &str) -> Launch {
    single(launch(), Ok(response(script)), &Recorder::default()).unwrap()
}

#[test]
fn five_chunks_separate_display_from_history() {
    let pilot = Recorder::default();
    let launch = single(launch(), Ok(response("think signed both open close stop")), &pilot).unwrap();
    assert!(matches!(&pilot.events.borrow()[..],
        [Delta::Model(m), Delta::Reasoning(a), Delta::Reasoning(b), Delta::Text(t), Delta::ToolCall { index:2,call },
        Delta::Arguments{index:2,fragment:a1},Delta::Arguments{index:2,fragment:a2},Delta::Finished(result)]
        if m == "served" && a == "需要先" && b == "读取文件" && t == "我来检查。" && call.id.as_deref()==Some("a") && call.name == "read_file"
        && format!("{a1}{a2}")==r#"{"path":"a.txt"}"# && result.identity==call.identity && matches!(result.outcome,Outcome::Unresolved)));
    let burn = &launch.trajectory[0];
    assert_eq!(burn.served.as_deref(), Some("served"));
    assert_eq!(burn.output.len(), 3);
    assert!(matches!(&burn.output[0].content, Content::Reasoning(s) if s == "需要先读取文件"));
    assert_eq!(burn.output[0].echo, Some(json!("signature")));
    assert!(matches!(&burn.output[1].content, Content::Text(s) if s == "我来检查。"));
    let Content::ToolCall(call) = &burn.output[2].content else { panic!() };
    assert_eq!(call.arguments, r#"{"path":"a.txt"}"#);
    assert_eq!(call.identity, "local-a");
    assert!(matches!(burn.results[0].outcome, Outcome::Unresolved));
    assert_eq!(launch.trajectory.len(), 2);
}

#[test]
fn text_ends_once_and_preserves_the_generation_reason() {
    for (script, expected) in [
        ("say say stop", StopReason::Stop),
        ("say say length", StopReason::Length),
        ("say say filter", StopReason::ContentFilter),
    ] {
        let launch = run(script);
        assert_eq!(launch.trajectory.len(), 1);
        let burn = &launch.trajectory[0];
        assert_eq!(burn.stop, expected);
        assert!(matches!(&burn.output[0].content, Content::Text(s) if s == "我来检查。我来检查。"));
        assert!(matches!(
            (expected, launch.landing.unwrap().0),
            (StopReason::Stop, Landing::Stop) | (StopReason::Length, Landing::Length) | (StopReason::ContentFilter, Landing::ContentFilter)
        ));
    }
}

#[test]
fn length_pairs_incomplete_arguments_with_the_correct_call() {
    let launch = run("both other open length");
    assert_eq!(launch.trajectory.len(), 2);
    let burn = &launch.trajectory[0];
    assert!(matches!(&burn.output[1].content, Content::ToolCall(c) if c.arguments == r#"{"path":"#));
    assert_eq!(burn.results.len(), 2);
    let result = &burn.results[0];
    assert_eq!(result.identity, "local-a");
    assert_eq!(result.id.as_deref(), Some("a"));
    assert!(matches!(result.outcome, Outcome::IncompleteArguments));
    assert_eq!(burn.results[1].identity, "local-b");
    assert!(matches!(burn.results[1].outcome, Outcome::Unresolved));
}

#[test]
fn malformed_or_interrupted_response_never_commits_a_partial_burn() {
    assert!(response("say stop").finish().is_err());
    for script in ["say", "say conflict stop", "echo stop", "open stop", "both both stop"] {
        let launch = run(script);
        assert!(matches!(launch.landing, Some((Landing::Failed(_), _))), "{script}");
        assert!(launch.trajectory.is_empty(), "{script}");
    }
}

#[test]
fn cancellation_and_request_failure_keep_previous_burns() {
    let mut previous = run("say stop");
    previous.landing = None;
    let pilot = Recorder {
        cancel_after_first: true,
        ..Default::default()
    };
    let mut aborted = single(previous, Ok(response("both stop")), &pilot).unwrap();
    assert_eq!(pilot.events.borrow().len(), 1);
    assert!(matches!(aborted.landing, Some((Landing::Aborted, _))));
    assert_eq!(aborted.trajectory.len(), 1);
    aborted.landing = None;
    let failed = single::<Script>(aborted, Err(Error::Protocol("broken".into())), &Recorder::default()).unwrap();
    assert!(matches!(failed.landing, Some((Landing::Failed(msg), _)) if msg.contains("broken")));
    assert_eq!(failed.trajectory.len(), 1);
}

#[test]
fn messages_preserves_distinct_text_blocks_for_editing() {
    use crate::protocol::messages::Messages;
    let response = sse::<Messages>(
        r#"data: {"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"甲"}}
data: {"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":"乙"}}
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}
"#
        .into(),
    );
    let pilot = Recorder::default();
    let turn = single(launch(), Ok(response), &pilot).unwrap();
    assert!(matches!(&pilot.events.borrow()[..],[Delta::Text(a),Delta::Text(b)] if a=="甲" && b=="乙"));
    let output = &turn.trajectory[0].output;
    assert_eq!(output.len(), 2);
    assert!(matches!(&output[0].content,Content::Text(t) if t=="甲"));
    assert!(matches!(&output[1].content,Content::Text(t) if t=="乙"));
}

#[test]
fn a_final_delta_is_delivered_before_length_landing() {
    use crate::protocol::chat_completions::ChatCompletions;
    let response = sse::<ChatCompletions>(
        r#"data: {"choices":[{"delta":{"content":"最后"},"finish_reason":"length"}]}
"#
        .into(),
    );
    let pilot = Recorder::default();
    let turn = single(launch(), Ok(response), &pilot).unwrap();
    assert!(matches!(&pilot.events.borrow()[..],[Delta::Text(t)] if t=="最后"));
    assert!(matches!(turn.landing, Some((Landing::Length, _))));
    assert_eq!(turn.trajectory[0].stop, StopReason::Length);
    assert!(matches!(&turn.trajectory[0].output[0].content,Content::Text(t) if t=="最后"));
}

#[test]
fn feedback_continues_even_when_every_call_failed_and_stops_before_request_21() {
    for last in ["say stop", "both other open length"] {
        let turn = run_launch(&Shiomi::default(), launch(), &Recorder::default(), |l| {
            assert!(l.trajectory.len() < 20);
            Ok(response(match l.trajectory.len() {
                0 => "both open length",
                19 => last,
                _ => "other filter",
            }))
        })
        .unwrap();
        assert_eq!(turn.trajectory.len(), 20);
        assert!(matches!(turn.trajectory[0].results[0].outcome, Outcome::IncompleteArguments));
        if last == "say stop" {
            assert!(matches!(turn.landing, Some((Landing::Stop, _))));
        } else {
            assert!(matches!(turn.landing, Some((Landing::Length, _))));
            assert_eq!(turn.trajectory[19].results.len(), 2);
        }
    }
}

#[test]
fn batch_execution_obeys_output_order_and_commit_boundary() {
    use crate::app::approval::Choice;
    use crate::tool::{RegisteredTool, Tool};
    use std::sync::{Arc, Mutex};
    type Log = Arc<Mutex<Vec<String>>>;
    struct Read(Log);
    impl Tool for Read {
        const NAME: &'static str = "read_file";
        const DESCRIPTION: &'static str = "read";
        type Args = serde_json::Value;
        type Output = String;
        fn invoke(&self, _cwd: &std::path::Path, args: Self::Args) -> Result<String, String> {
            self.0.lock().unwrap().push(args["path"].to_string());
            Ok("done".into())
        }
    }
    struct Reviewer(Log, usize, RefCell<Vec<String>>);
    impl Pilot for Reviewer {
        fn approve(&self, mut batch: Batch) -> Result<Option<Vec<Verdict>>, Error> {
            assert_eq!(batch.items.len(), 3);
            batch.items[2].choice = Some(Choice::Once);
            batch.items[1].choice = Some(Choice::Deny(Some("skip".into())));
            batch.items[0].choice = Some(Choice::Once);
            assert!(self.0.lock().unwrap().is_empty());
            if self.1 == 0 {
                return Ok(None);
            }
            Ok(batch.verdicts())
        }
        fn telemetry(&self, delta: Delta) {
            let event = match delta {
                Delta::Started { identity, position, total } => format!("{identity} {position}/{total}"),
                Delta::Finished(result) => format!("{} done", result.identity),
                _ => return,
            };
            self.2.borrow_mut().push(event);
        }
        fn aborted(&self) -> bool {
            self.1 == 1 && !self.0.lock().unwrap().is_empty()
        }
    }
    for mode in 0..3 {
        let log = Log::default();
        let app = Shiomi::open(
            std::env::temp_dir().join("shiomi-batch-test"),
            vec![RegisteredTool::new(Read(log.clone()))],
        )
        .unwrap();
        let reviewer = Reviewer(log.clone(), mode, RefCell::default());
        let turn = run_launch(&app, launch(), &reviewer, |l| {
            Ok(response(if l.trajectory.is_empty() {
                "both open close other third stop"
            } else {
                assert_eq!(mode, 2);
                assert_eq!(l.trajectory[0].results.len(), 3);
                "say stop"
            }))
        })
        .unwrap();
        let results = &turn.trajectory[0].results;
        assert_eq!(results.len(), 3);
        assert_eq!(log.lock().unwrap().len(), mode);
        let mut events = vec!["local-a done", "local-b done", "local-c done"];
        if mode > 0 {
            events.swap(0, 1);
            events.insert(1, "local-a 1/2");
        }
        if mode == 2 {
            events.insert(3, "local-c 2/2");
        }
        assert_eq!(*reviewer.2.borrow(), events);
        if mode == 0 {
            assert!(results.iter().all(|r| matches!(r.outcome, Outcome::Aborted)));
        } else {
            assert!(matches!(&results[1].outcome,Outcome::Denied(Some(note)) if note=="skip"));
            assert_eq!(results[0].description.as_deref(), Some("done"));
            assert_eq!(log.lock().unwrap()[0], "\"a.txt\"");
            if mode == 1 {
                assert!(matches!(results[2].outcome, Outcome::Aborted));
            } else {
                assert_eq!(log.lock().unwrap()[1], "\"c.txt\"");
            }
        }
        assert_eq!(matches!(turn.landing, Some((Landing::Aborted, _))), mode != 2);
    }
}

#[test]
fn messages_preserves_missing_ids_and_truncation_without_executing_a_placeholder() {
    use crate::protocol::messages::Messages;
    let stream = sse::<Messages>(
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"get_time","input":{}}}
data: {"type":"content_block_stop","index":0}
data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"get_time","input":{}}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"x\":"}}
data: {"type":"message_delta","delta":{"stop_reason":"max_tokens"}}
"#
        .into(),
    );
    let mut burn = receive(stream, &Recorder::default()).unwrap();
    resolve_batch(&Shiomi::default(), &std::env::temp_dir(), &mut burn, &Recorder::default()).unwrap();
    assert_ne!(burn.results[0].identity, burn.results[1].identity);
    assert!(matches!(burn.results[0].outcome, Outcome::Unresolved));
    assert!(matches!(burn.results[1].outcome, Outcome::IncompleteArguments));
    let mut turn = launch();
    turn.trajectory.push(burn);
    let wire = json!(Messages::request("model", json!({}), "", &[], [&turn]));
    let messages = &wire["messages"].as_array().unwrap()[1..];
    for i in 0..2 {
        assert_eq!(messages[1]["content"][i]["id"], messages[2]["content"][i]["tool_use_id"]);
        assert_eq!(messages[1]["content"][i]["input"], json!({}));
    }
    assert!(messages[2]["content"][1]["content"].as_str().unwrap().contains(r#"{"x":"#));
}
