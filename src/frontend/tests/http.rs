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
    reply_with(listener, |_| data.to_owned())
}

fn reply_with(listener: &TcpListener, respond: impl FnOnce(&Value) -> String) -> Value {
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
    let request = serde_json::from_slice(&body).unwrap();
    let data = respond(&request);
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        data.len(),
        data
    )
    .unwrap();
    request
}

fn exchange<P, V, M>(listener: &TcpListener, protocol: P, provider: V, model: M, sse: &'static str) -> Value
where
    P: Protocol + Send + Sync + 'static,
    V: Serves<P> + Send + Sync + 'static,
    M: ModelFor<V> + Send + Sync + 'static,
{
    let home = test_app().home().unwrap().to_owned();
    let dir = home.join("system");
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(&dir).unwrap();
    let entry = dir.join("AGENTS.md");
    std::fs::write(&entry, "最初").unwrap();
    let app = test_app();
    let server = listener.try_clone().unwrap();
    let worker = thread::spawn(move || std::array::from_fn::<_, 6, _>(|_| reply(&server, sse)));
    let craft = Craft::new(protocol, LocalProvider(provider), LocalModel(model), Reasoning::Low, app.clone());
    let mut session = Session::open(Opened::Live(Program::new(craft.binding())), craft).unwrap();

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
    std::fs::write(&entry, "规则").unwrap();
    session.send("继续".into(), None).unwrap();
    while session.busy() {
        session.next_delta(true).unwrap();
    }
    assert!(matches!(session.program().launches[1].landing, Some((Landing::Stop, _))));
    let a = session.environment().clone();
    let project = std::env::temp_dir();
    session.set_cwd(&project).unwrap();
    let b = session.environment().clone();
    assert_ne!(a, b);
    assert_eq!(a.cwd, a.home);
    assert_eq!(a.home, b.home);
    let send = |s: &mut Session<_>, text: &str, replace| {
        s.send(text.into(), replace).unwrap();
        while s.busy() {
            s.next_delta(true).unwrap();
        }
    };
    send(&mut session, "第三轮", None);
    session.set_cwd(&a.home).unwrap();
    send(&mut session, "第四轮", None);
    let turns = &session.program().launches;
    assert_eq!(turns.iter().map(|l| &l.environment).collect::<Vec<_>>(), [&a, &a, &b, &a]);
    session.set_cwd(&project).unwrap();
    session.edit_text(0, 0, 1, "保留".into()).unwrap();
    assert_eq!(session.program().launches[0].environment, a);
    assert_eq!(session.environment(), &b);
    app.set_system_files(vec!["extra.md".into()]).unwrap();
    send(&mut session, "重发", None);
    assert!(matches!(&session.program().launches[1].landing, Some((Landing::Failed(e), _)) if e.contains("extra.md")));
    std::fs::write(dir.join("extra.md"), "补充").unwrap();
    send(&mut session, "重发", Some(1));
    app.set_system_files(vec![]).unwrap();
    session.set_cwd(&a.home).unwrap();
    send(&mut session, "编辑", Some(1));
    let [initial, next, _, fourth, retry, edited] = worker.join().unwrap();
    let users = |body: &Value| {
        body["messages"]
            .as_array()
            .or_else(|| body["contents"].as_array())
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "user")
            .map(|m| {
                m["content"]
                    .as_str()
                    .unwrap_or_else(|| m["parts"][0]["text"].as_str().unwrap())
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    let ca = a.context_after(None).unwrap();
    let cb = b.context_after(None).unwrap();
    assert_eq!(users(&fourth), [ca.as_str(), "问题", "继续", &cb, "第三轮", &ca, "第四轮"]);
    assert_eq!(users(&retry), [ca.as_str(), "问题", &cb, "重发"]);
    assert_eq!(users(&edited), [ca.as_str(), "问题", "编辑"]);
    let system = |body: &Value| {
        body["system"]
            .as_str()
            .or_else(|| body["messages"][0]["content"].as_str())
            .or_else(|| body["systemInstruction"]["parts"][0]["text"].as_str())
            .unwrap()
            .to_owned()
    };
    assert_eq!(system(&initial), "最初");
    assert_eq!(system(&retry), "规则\n\n补充");
    assert_eq!(system(&edited), "规则");
    assert!(json!(session.program()).get("briefing").is_none());
    std::fs::remove_dir_all(home).unwrap();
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
    let context = test_app().environment().unwrap().context_after(None).unwrap();
    let history = json!([{"role":"user","content":context},{"role":"user","content":"问题"},{"role":"assistant","content":"修订"},{"role":"user","content":"继续"}]);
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
            {"role":"user","parts":[{"text":context}]},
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
        use clap::Parser;
        let cli = crate::Cli::try_parse_from(["shiomi", "one-shot", "--cwd", "."]).unwrap();
        let result = crate::launch(
            crate::Shell::OneShot,
            Messages,
            LocalProvider(DS),
            LocalModel(DeepSeek::Flash),
            Reasoning::Low,
            cli.cwd,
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
        let expected = Environment {
            home: home.clone(),
            cwd: std::env::current_dir().unwrap(),
        };
        assert_eq!(first["messages"][0]["content"], expected.context_after(None).unwrap());
        if policy == "disabled" {
            let tools = first["tools"].as_array().unwrap();
            assert_eq!(tools.len(), 9);
            assert!(tools.iter().all(|t| t["name"] != "get_time"));
        } else {
            assert_eq!(first["tools"][0]["name"], "get_time");
            assert_eq!(first["tools"][0]["input_schema"]["type"], "object");
        }
        let Some(next) = second else { continue };
        assert!(String::from_utf8_lossy(&output.stdout).contains("[get_time]\ndone"));
        assert_eq!(next["system"], first["system"]);
        let history = next["messages"].as_array().unwrap();
        assert_eq!(history.len(), 4);
        assert_eq!(history[0], first["messages"][0]);
        assert_eq!(history[0]["role"], "user");
        assert!(history[0]["content"].as_str().unwrap().contains("<environment_context>"));
        let history = &history[1..];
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

#[test]
fn files_round_trip_and_edit_retains_only_the_selected_burn_and_its_predecessors() {
    use shiomi::app::{Shiomi, approval::Choice};
    use std::fs;
    static FILES: OnceLock<SocketAddr> = OnceLock::new();
    struct Local;
    impl Provider for Local {
        const NAME: &'static str = "files";
        const KEY_ENV: &'static str = "";
        fn key(&self) -> Result<String, Error> {
            Ok("local".into())
        }
    }
    impl Serves<Messages> for Local {
        type Reasoning = <DS as Serves<Messages>>::Reasoning;
        fn url(_: &str) -> String {
            format!("http://{}/", FILES.get().unwrap())
        }
    }
    impl ModelFor<Local> for Local {
        fn name(&self) -> &'static str {
            "local"
        }
    }
    fn call(name: &str, args: Value) -> String {
        [
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"检查"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":name,"id":name,"input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":args.to_string()}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        ]
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect()
    }
    const END: &str = "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"完成\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n";
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    FILES.set(listener.local_addr().unwrap()).unwrap();
    let server = thread::spawn(move || {
        [
            reply(&listener, &call("get_time", json!({}))),
            reply_with(&listener, |request| {
                call(
                    "write_file",
                    json!({"path":"test.txt","content":request["messages"][3]["content"][0]["content"]}),
                )
            }),
            reply(&listener, &call("read_file", json!({"path":"test.txt"}))),
            reply(&listener, &call("delete_file", json!({"path":"test.txt"}))),
            reply(
                &listener,
                &call("move_path", json!({"source":"src","destination":"dst","overwrite":true})),
            ),
            reply(&listener, END),
            reply(&listener, END),
        ]
    });
    let home = std::env::temp_dir().join(format!("shiomi-file-http-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let cwd = home.join("project");
    fs::create_dir_all(cwd.join("src")).unwrap();
    fs::create_dir_all(cwd.join("dst/z")).unwrap();
    fs::write(cwd.join("src/a"), "a").unwrap();
    fs::write(cwd.join("src/z"), "z").unwrap();
    fs::write(home.join("test.txt"), "home").unwrap();
    let app = Shiomi::open("Test".into(), home.clone(), shiomi::tool::builtins()).unwrap();
    let craft = Craft::new(Messages, Local, Local, Reasoning::Low, app);
    let mut session = Session::open(Opened::Live(Program::new(craft.binding())), craft).unwrap();
    session.set_cwd(&cwd).unwrap();
    session.interactive = true;
    session.send("检查时间并验证文件操作".into(), None).unwrap();
    let file = cwd.join("test.txt");
    let mut visible = Vec::new();
    let mut time = String::new();
    while session.busy() {
        match session.next_delta(true).unwrap() {
            Some(Delta::ToolCall { call, .. }) => visible.push(call.name),
            Some(Delta::Finished(result)) if result.name == "get_time" => {
                let Outcome::Executed { detail, .. } = result.outcome else { panic!() };
                time = detail;
            }
            _ => {}
        }
        if let Some(batch) = session.batch_mut() {
            let item = &mut batch.items[0];
            match item.call.name.as_str() {
                "write_file" | "move_path" => assert!(!file.exists()),
                "read_file" | "delete_file" => assert_eq!(fs::read_to_string(&file).unwrap(), time),
                _ => {}
            }
            item.choice = Some(Choice::Once);
            assert!(session.submit());
        }
    }
    assert_eq!(visible, ["get_time", "write_file", "read_file", "delete_file", "move_path"]);
    assert_eq!(session.program().launches.len(), 1);
    assert_eq!(session.program().launches[0].trajectory.len(), 6);
    let burns = &session.program().launches[0].trajectory;
    let Outcome::Executed { success: false, detail, .. } = &burns[4].results[0].outcome else {
        panic!()
    };
    assert!(detail.contains("已完成") && detail.contains("类型冲突"));
    assert!(cwd.join("dst/a").is_file() && cwd.join("src/z").is_file());
    let results = burns[..5]
        .iter()
        .map(|b| match &b.results[0].outcome {
            Outcome::Executed { detail, .. } => detail.clone(),
            _ => panic!(),
        })
        .collect::<Vec<_>>();
    assert_eq!(serde_json::from_str::<Value>(&results[2]).unwrap()["content"], time);
    session.edit_text(0, 2, 0, "已读".into()).unwrap();
    session.send("继续".into(), None).unwrap();
    while session.busy() {
        session.next_delta(true).unwrap();
    }
    let requests = server.join().unwrap();
    for (i, name) in visible.iter().enumerate() {
        let messages = requests[i + 1]["messages"].as_array().unwrap();
        let result = &messages.last().unwrap()["content"][0];
        assert_eq!(result["tool_use_id"], *name);
        assert_eq!(result["content"], results[i]);
        assert_eq!(result["is_error"], i == 4);
    }
    let edited = requests[6]["messages"].to_string();
    assert!(edited.contains("已读") && edited.contains("read_file") && !edited.contains("delete_file") && !edited.contains("move_path"));
    assert_eq!(session.program().launches[0].trajectory.len(), 3);
    assert!(!file.exists());
    assert_eq!(fs::read_to_string(home.join("test.txt")).unwrap(), "home");
    fs::remove_dir_all(home).unwrap();
}
