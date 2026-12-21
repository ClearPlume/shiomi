use super::*;
use shiomi::flight::Craft;
use shiomi::model::{DeepSeek, Gemini};
use shiomi::protocol::{Protocol, Serves, chat_completions::ChatCompletions, generate_content::GenerateContent, messages::Messages};
use shiomi::provider::{ModelFor, Provider, deepseek::DS, google::Google};
use shiomi::request::Reasoning;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::OnceLock;
use std::thread;

static ENDPOINT: OnceLock<SocketAddr> = OnceLock::new();

// Use the real model names and reasoning serializers, but no credentials or remote endpoint.
struct LocalProvider<V>(V);
impl<V> Provider for LocalProvider<V> {
    const NAME: &'static str = "local";
    const KEY_ENV: &'static str = "";
    fn key(&self) -> Result<String, Error> {
        Ok("local".into())
    }
}
impl<P: Protocol, V: Serves<P>> Serves<P> for LocalProvider<V> {
    type Reasoning = V::Reasoning;
    fn url(_: &str) -> String {
        format!("http://{}/", ENDPOINT.get().unwrap())
    }
}
struct LocalModel<M>(M);
impl<V: Provider, M: ModelFor<V>> ModelFor<LocalProvider<V>> for LocalModel<M> {
    fn name(&self) -> &'static str {
        self.0.name()
    }
}

fn reply(listener: &TcpListener, data: &str) -> Value {
    let (mut socket, _) = listener.accept().unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut reader = BufReader::new(&socket);
    let mut size = None;
    for line in reader.by_ref().lines() {
        let line = line.unwrap();
        if line.is_empty() {
            break;
        }
        if let Some(length) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            size = Some(length.trim().parse::<usize>().unwrap());
        }
    }
    let mut body = vec![0; size.unwrap()];
    reader.read_exact(&mut body).unwrap();
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        data.len(),
        data
    )
    .unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn exchange<P, V, M>(listener: &TcpListener, protocol: P, provider: V, model: M, sse: &'static str) -> Value
where
    P: Protocol + Send + Sync + 'static,
    V: Serves<P> + Send + Sync + 'static,
    M: ModelFor<V> + Send + Sync + 'static,
{
    let server = listener.try_clone().unwrap();
    let worker = thread::spawn(move || [reply(&server, sse), reply(&server, sse)]);
    let craft = Craft::new(protocol, LocalProvider(provider), LocalModel(model), Reasoning::Low, Default::default());
    let mut session = Session::open(Opened::Live(Program::new(craft.binding(), "规则".into())), craft);

    session.send("问题".into(), None).unwrap();
    let mut visible = String::new();
    while session.busy() {
        match session.next_delta(true).unwrap() {
            Some(Delta::Text(t) | Delta::Reasoning(t)) => visible.push_str(&t),
            _ => {}
        }
    }
    let first = &session.program().launches[0];
    if let Some((Landing::Failed(e), _)) = &first.landing {
        panic!("{e}")
    }
    assert_eq!(visible, "思考答案");
    assert!(matches!(first.landing, Some((Landing::Stop, _))));
    let burn = &first.trajectory[0];
    assert_eq!(burn.served.as_deref(), Some("served"));
    assert_eq!(
        json!(burn.output),
        json!([
            Element {
                content: Content::Reasoning("思考".into()),
                echo: None
            },
            text("答案")
        ])
    );
    session.edit_text(0, 0, 1, "修订".into()).unwrap();
    session.send("继续".into(), None).unwrap();
    while session.busy() {
        session.next_delta(true).unwrap();
    }
    assert!(matches!(session.program().launches[1].landing, Some((Landing::Stop, _))));
    let [initial, next] = worker.join().unwrap();
    assert!(initial.to_string().contains("问题"));
    assert!(!next.to_string().contains("思考"));
    next
}

#[test]
fn edited_history_round_trips_through_all_text_protocols() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    ENDPOINT.set(listener.local_addr().unwrap()).unwrap();
    let messages = exchange(
        &listener,
        Messages,
        DS,
        DeepSeek::Flash,
        r#"data: {"type":"message_start","message":{"model":"served"}}

data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"思考"}}

data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"答"}}

data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"案"}}

data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}

"#,
    );
    let history = json!([{"role":"user","content":"问题"},{"role":"assistant","content":"修订"},{"role":"user","content":"继续"}]);
    assert_eq!(messages["system"], "规则");
    assert_eq!(messages["model"], "deepseek-v4-flash");
    assert_eq!(messages["messages"], history);
    assert_eq!(messages["stream"], true);
    assert_eq!(messages["thinking"]["type"], "enabled");
    let chat = exchange(
        &listener,
        ChatCompletions,
        DS,
        DeepSeek::Flash,
        r#"data: {"model":"served","choices":[{"delta":{"reasoning_content":"思","content":""}}]}

data: {"choices":[{"delta":{"reasoning":"考","content":"答"}}]}

data: {"choices":[{"delta":{"content":"案"},"finish_reason":"stop"}]}

data: [DONE]

"#,
    );
    assert_eq!(chat["messages"][0], json!({"role":"system","content":"规则"}));
    assert_eq!(&chat["messages"].as_array().unwrap()[1..], history.as_array().unwrap());
    assert_eq!(chat["stream"], true);
    assert_eq!(chat["reasoning_effort"], "low");
    let google = exchange(
        &listener,
        GenerateContent,
        Google,
        Gemini::Flash,
        r#"data: {"modelVersion":"served","candidates":[{"content":{"parts":[{"thought":true,"text":"思考"},{"text":"答"}]}}]}

data: {"candidates":[{"content":{"parts":[{"text":"案"}]},"finishReason":"STOP"}]}

"#,
    );
    assert_eq!(google["systemInstruction"], json!({"parts":[{"text":"规则"}]}));
    assert_eq!(google["generationConfig"]["thinkingConfig"]["thinkingLevel"], "LOW");
    assert_eq!(
        google["contents"],
        json!([
            {"role":"user","parts":[{"text":"问题"}]},
            {"role":"model","parts":[{"text":"修订"}]},
            {"role":"user","parts":[{"text":"继续"}]}
        ])
    );
}
