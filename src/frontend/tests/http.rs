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

pub(in crate::frontend) fn reply(listener: &TcpListener, data: &str) -> Value {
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
        if let Some(Delta::Text(t) | Delta::Reasoning(t)) = session.next_delta(true).unwrap() {
            visible.push_str(&t);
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

// Run the same OneShot entry point in a child with a real stdin pipe. The local
// provider exists only in tests, so the production endpoint cannot be redirected.
#[test]
fn one_shot_messages_with_piped_input() {
    use std::fs;
    use std::process::{Command, Stdio};
    const PORT: &str = "SHIOMI_TEST_LOOPBACK_PORT";
    if let Ok(port) = std::env::var(PORT) {
        ENDPOINT.set(SocketAddr::from(([127, 0, 0, 1], port.parse::<u16>().unwrap()))).unwrap();
        let result = crate::launch(
            crate::Shell::OneShot,
            Messages,
            LocalProvider(DS),
            LocalModel(DeepSeek::Flash),
            Reasoning::Low,
        );
        if let Err(error) = result {
            eprintln!("Error: {error}");
            std::process::exit(1);
        }
        return;
    }

    const CALL: &str = r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"proof"}}
data: {"type":"content_block_stop","index":0}
data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"remote","name":"get_time","input":{}}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{"}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"}"}}
data: {"type":"content_block_stop","index":1}
data: {"type":"message_delta","delta":{"stop_reason":"tool_use"}}
"#;
    const ANSWER: &str = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}
"#;
    let home = std::env::temp_dir().join(format!("shiomi-oneshot-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let config = home.join("settings.toml");
    for policy in ["ask", "allow", "disabled"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let first = reply(&listener, CALL);
            let second = (policy != "ask").then(|| reply(&listener, ANSWER));
            (first, second)
        });
        fs::write(&config, format!("[tools]\nget_time = \"{policy}\"")).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "frontend::tests::http::one_shot_messages_with_piped_input", "--nocapture"])
            .env(PORT, port.to_string())
            .env("AGENT_HOME", &home)
            .env("AGENT_NAME", "Sakura")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"time?").unwrap();
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(if policy == "ask" { 1 } else { 0 }), "{stderr}");
        if policy == "ask" {
            assert!(stderr.contains("无法审批 get_time"), "{stderr}");
        }
        let (first, second) = server.join().unwrap();
        assert_eq!(first["system"].as_str().unwrap().trim(), "You are Sakura.");
        if policy == "disabled" {
            assert!(first.get("tools").is_none());
        } else {
            assert_eq!(first["tools"][0]["name"], "get_time");
            assert_eq!(first["tools"][0]["input_schema"]["type"], "object");
        }
        let Some(next) = second else { continue };
        assert!(String::from_utf8_lossy(&output.stdout).contains("[get_time]\ndone"));
        assert_eq!(next["system"], first["system"]);
        let history = next["messages"].as_array().unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0]["content"], "time?");
        assert_eq!(history[1]["content"][0]["signature"], "proof");
        assert_eq!(
            history[1]["content"][1],
            json!({"type":"tool_use","id":"remote","name":"get_time","input":{}})
        );
        let result = &history[2]["content"][0];
        assert_eq!(result["tool_use_id"], "remote");
        assert_eq!(result["is_error"], policy == "disabled");
        if policy == "allow" {
            chrono::DateTime::parse_from_rfc3339(result["content"].as_str().unwrap()).unwrap();
        }
    }
    fs::remove_file(home.join("system/AGENTS.md")).unwrap();
    fs::remove_dir(home.join("system")).unwrap();
    fs::remove_file(config).unwrap();
    fs::remove_dir(home).unwrap();
}
