use super::*;
use shiomi::app::Shiomi;
use shiomi::catalog::{Catalog, CatalogProvider, Model, ModelInfo, ProviderId};
use shiomi::protocol::{Protocol, Serves, chat_completions::ChatCompletions, generate_content::GenerateContent, messages::Messages};
use shiomi::provider::{Provider, deepseek::DS, google::Google};
use shiomi::request::Reasoning;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::thread;

#[derive(Clone)]
struct Local(SocketAddr, &'static str);
impl Provider for Local {
    const NAME: &'static str = "local";
    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        Ok(vec![ModelInfo {
            id: self.1.into(),
            name: None,
            description: None,
            created_at: None,
        }])
    }
    fn key(&self) -> Result<&str, Error> {
        Ok("local")
    }
}
impl CatalogProvider for Local {
    const ID: ProviderId = ProviderId::DeepSeek;
}

macro_rules! loopback {
    ($protocol:ty, $provider:ty) => {
        impl Serves<$protocol> for Local {
            type Reasoning = <$provider as Serves<$protocol>>::Reasoning;
            fn reasoning(_: &Model<Self>, value: Reasoning) -> Self::Reasoning {
                value.into()
            }
            fn url(&self, _: &str) -> String {
                format!("http://{}/", self.0)
            }
        }
    };
}
loopback!(Messages, DS);
loopback!(ChatCompletions, DS);
loopback!(GenerateContent, Google);

pub(in crate::frontend) struct Loopback<P>(Shiomi, P, Model<Local>);
impl<P: Protocol> Loopback<P> {
    pub(in crate::frontend) fn new(app: Shiomi, protocol: P, address: SocketAddr, id: &'static str) -> Self {
        let dir = std::env::temp_dir().join(format!("shiomi-loopback-{}-{}", std::process::id(), address.port()));
        std::fs::create_dir(&dir).unwrap();
        let model = Catalog::load(&dir, Local(address, id)).resolve(id).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        Self(app, protocol, model)
    }
}
impl<P: Protocol + Send + Sync + 'static> Fly for Loopback<P>
where
    Local: Serves<P>,
{
    fn app(&self) -> Shiomi {
        self.0.clone()
    }
    fn binding(&self) -> Binding {
        Binding {
            provider: Local::NAME.into(),
            protocol: P::NAME.into(),
            model: self.2.id().into(),
        }
    }
    fn fly<T: Pilot>(
        &self,
        program: &Program,
        directive: String,
        environment: Environment,
        reasoning: Reasoning,
        pilot: &T,
    ) -> Result<Launch, Error> {
        shiomi::flight::Flight {
            app: &self.0,
            program,
            directive,
            environment,
            reasoning,
            pilot,
        }
        .fly(&self.1, &self.2)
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

fn exchange<P>(listener: &TcpListener, protocol: P, model: &'static str, sse: &'static str) -> Value
where
    P: Protocol + Send + Sync + 'static,
    Local: Serves<P>,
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
    let craft = Loopback::new(app.clone(), protocol, listener.local_addr().unwrap(), model);
    let mut session = Session::unselected(app.clone(), None).unwrap();
    session.bind(craft, Reasoning::Low).unwrap();
    let binding = session.program().binding.as_ref().unwrap();
    assert_eq!(binding.protocol, P::NAME);
    assert_eq!(binding.provider, Local::NAME);
    assert_eq!(binding.model, model);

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
    assert_eq!(session.program().launches[1].reasoning, Reasoning::Low);
    session.set_reasoning(Reasoning::Max).unwrap();
    send(&mut session, "重发", Some(1));
    assert_eq!(session.program().launches[1].reasoning, Reasoning::Max);
    session.set_reasoning(Reasoning::None).unwrap();
    app.set_system_files(vec![]).unwrap();
    session.set_cwd(&a.home).unwrap();
    send(&mut session, "编辑", Some(1));
    let [initial, next, _, fourth, retry, edited] = worker.join().unwrap();
    let binding = session.program().binding.as_ref().unwrap();
    assert_eq!(session.program().launches[0].model, binding.model);
    if let Some(request_model) = initial.get("model") {
        assert_eq!(request_model, &binding.model);
    }
    assert_eq!(session.program().launches[0].reasoning, Reasoning::Low);
    assert_eq!(session.program().launches[1].reasoning, Reasoning::None);
    if retry.get("contents").is_some() {
        assert_eq!(retry["generationConfig"]["thinkingConfig"]["thinkingLevel"], "HIGH");
        assert_eq!(edited["generationConfig"]["thinkingConfig"]["thinkingLevel"], "MINIMAL");
    } else {
        assert!(retry["reasoning_effort"] == "max" || retry["output_config"]["effort"] == "max");
        assert_eq!(edited["thinking"]["type"], "disabled");
    }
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
    let messages = exchange(
        &listener,
        Messages,
        "deepseek-flash",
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
    assert_eq!(messages["model"], "deepseek-flash");
    assert_eq!(messages["messages"], history);
    assert_eq!(messages["stream"], true);
    assert_eq!(messages["thinking"]["type"], "enabled");
    let chat = exchange(
        &listener,
        ChatCompletions,
        "deepseek-flash",
        r#"data: {"model":"served","choices":[{"delta":{"reasoning":"思","content":""}}]}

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
        "models/gemini-3.8-flash",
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
    use shiomi::app::Shiomi;
    use std::fs;
    use std::process::{Command, Stdio};
    const PORT: &str = "SHIOMI_TEST_LOOPBACK_PORT";
    if let Ok(port) = std::env::var(PORT) {
        let address = SocketAddr::from(([127, 0, 0, 1], port.parse::<u16>().unwrap()));
        use clap::Parser;
        let home = std::env::var("SHIOMI_TEST_HOME").unwrap();
        let cli = crate::Cli::try_parse_from(["shiomi", "one-shot", "--home", &home, "--cwd", "."]).unwrap();
        let craft = Loopback::new(
            Shiomi::open(Shiomi::resolve_home(cli.home).unwrap(), shiomi::tool::builtins()).unwrap(),
            Messages,
            address,
            "deepseek-flash",
        );
        let mut session = Session::unselected(craft.app(), None).unwrap();
        session.bind(craft, Reasoning::Low).unwrap();
        session.set_cwd(&cli.cwd.unwrap()).unwrap();
        let result = OneShot::new(session).run();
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
    fs::create_dir(home.join("system")).unwrap();
    fs::write(home.join("system/AGENTS.md"), "You are Sakura.").unwrap();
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
            .env("SHIOMI_TEST_HOME", &home)
            .env("AGENT_HOME", home.join("ignored"))
            .env("AGENT_NAME", "IgnoredLegacyName")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"time?").unwrap();
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stderr.contains("可输入多行"), "{stderr}");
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
fn files_round_trip_and_edit_truncates_history_without_reverting_side_effects() {
    use shiomi::app::{Shiomi, approval::Choice};
    use std::fs;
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
    let address = listener.local_addr().unwrap();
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
    let app = Shiomi::open(home.clone(), shiomi::tool::builtins()).unwrap();
    let craft = Loopback::new(app, Messages, address, "local");
    let mut session = Session::open(Opened::Live(Program::new(craft.binding())), Executor::ready(craft)).unwrap();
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
    let edited = requests[6]["messages"].as_array().unwrap();
    let before_read = requests[2]["messages"].as_array().unwrap();
    assert_eq!(&edited[..before_read.len()], before_read);
    assert_eq!(
        &edited[before_read.len()..],
        [json!({"role":"assistant","content":"已读"}), json!({"role":"user","content":"继续"})]
    );
    assert_eq!(session.program().launches[0].trajectory.len(), 3);
    assert!(!file.exists());
    assert_eq!(fs::read_to_string(home.join("test.txt")).unwrap(), "home");
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn parallel_calls_round_trip_after_edit() {
    use shiomi::app::{Shiomi, approval::Choice};
    fn run<P: Protocol + Send + Sync + 'static>(listener: &TcpListener, protocol: P, calls: &'static str, end: &'static str) -> [Value; 3]
    where
        Local: Serves<P>,
    {
        let server = listener.try_clone().unwrap();
        let worker = thread::spawn(move || [reply(&server, calls), reply(&server, end), reply(&server, end)]);
        let home = std::env::temp_dir().join(format!("shiomi-{}-calls-{}", P::NAME, std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let app = Shiomi::open(home.clone(), shiomi::tool::builtins()).unwrap();
        let specs = app.specs();
        let craft = Loopback::new(app, protocol, listener.local_addr().unwrap(), "local");
        let mut session = Session::open(Opened::Live(Program::new(craft.binding())), Executor::ready(craft)).unwrap();
        session.interactive = true;
        session.set_reasoning(Reasoning::Medium).unwrap();
        session.send("两次".into(), None).unwrap();
        assert!(session.set_reasoning(Reasoning::Max).is_err());
        let mut visible = Vec::new();
        let mut args = std::collections::BTreeMap::<usize, String>::new();
        while session.busy() {
            match session.next_delta(true).unwrap() {
                Some(Delta::ToolCall { index, call }) => visible.push((index, call.identity)),
                Some(Delta::Arguments { index, fragment }) => args.entry(index).or_default().push_str(&fragment),
                _ => {}
            }
            if let Some(batch) = session.batch_mut() {
                assert_eq!(batch.items.len(), 2);
                batch.items[0].choice = Some(Choice::Once);
                batch.items[1].choice = Some(Choice::Deny(Some("一次就够".into())));
                assert!(session.submit());
            }
        }
        let launch = &session.program().launches[0];
        if let Some((Landing::Failed(e), _)) = &launch.landing {
            panic!("{e}");
        }
        assert_eq!(launch.trajectory.len(), 2);
        assert_eq!(launch.reasoning, Reasoning::Medium);
        let burn = &launch.trajectory[0];
        assert_eq!(visible.len(), 2);
        assert_ne!(visible[0].1, visible[1].1);
        for ((index, identity), result) in visible.iter().zip(&burn.results) {
            assert_eq!(args[index], "{}");
            assert_eq!(identity, &result.identity);
            let Content::ToolCall(call) = &burn.output[*index].content else {
                panic!()
            };
            assert_eq!(call.arguments, "{}");
            assert_eq!(call.identity, *identity);
        }
        assert!(matches!(burn.results[0].outcome, Outcome::Executed { success: true, .. }));
        assert!(matches!(burn.results[1].outcome, Outcome::Denied(_)));
        let history = json!(P::request("local", json!({}), "", &specs, [launch]));
        if let Some(messages) = history["messages"].as_array() {
            assert_eq!(messages.last().unwrap()["reasoning_content"], "总结");
            let no_tools = json!(P::request("local", json!({}), "", &[], [launch]));
            assert!(no_tools.get("tools").is_none());
            assert!(!no_tools.to_string().contains("reasoning_content"));
        }
        let text = burn.output.iter().position(|e| matches!(e.content, Content::Text(_))).unwrap();
        session.edit_text(0, 0, text, "修订".into()).unwrap();
        session.send("继续".into(), None).unwrap();
        while session.busy() {
            session.next_delta(true).unwrap();
        }
        std::fs::remove_dir_all(home).unwrap();
        let requests = worker.join().unwrap();
        for body in &requests[..2] {
            if body.get("contents").is_some() {
                assert_eq!(body["generationConfig"]["thinkingConfig"]["thinkingLevel"], "MEDIUM");
            } else {
                assert_eq!(body["reasoning_effort"], "high");
            }
        }
        assert!(!requests[2].to_string().contains("完成"));
        requests
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let [first, next, edited] = run(
        &listener,
        ChatCompletions,
        r#"data: {"choices":[{"delta":{"reasoning_content":"想","content":"查","tool_calls":[{"index":0,"id":"a","function":{"name":"get_time","arguments":"{"}},{"index":1,"function":{"name":"get_time","arguments":"{}"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]},"finish_reason":"tool_calls"}]}

"#,
        r#"data: {"choices":[{"delta":{"reasoning_content":"总结","content":"完成"},"finish_reason":"stop"}]}

"#,
    );
    assert_eq!(first["tools"][0]["function"]["name"], "get_time");
    assert_eq!(first["tools"][0]["function"]["parameters"]["type"], "object");
    let m = &next["messages"];
    assert_eq!(m[3]["reasoning_content"], "想");
    assert_eq!(m[3]["tool_calls"][0]["function"]["arguments"], "{}");
    assert_eq!(m[4]["tool_call_id"], "a");
    assert_eq!(m[4]["role"], "tool");
    assert!(m[5]["tool_call_id"].is_string());
    assert_eq!(m[5]["tool_call_id"], m[3]["tool_calls"][1]["id"]);
    assert!(m[5]["content"].as_str().unwrap().contains("一次就够"));
    assert_eq!(edited["messages"][3]["content"], "修订");
    assert_eq!(edited["messages"][3]["reasoning_content"], "想");
    assert!(edited["messages"][3].get("tool_calls").is_none());
    assert_eq!(edited["messages"][4], json!({"role":"user","content":"继续"}));
    assert_eq!(edited["messages"].as_array().unwrap().len(), 5);
    let [first, next, edited] = run(
        &listener,
        GenerateContent,
        r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"id":"a","name":"get_time","args":{}},"thoughtSignature":"s"},{"text":"查","thoughtSignature":"t"},{"functionCall":{"name":"get_time"}}]},"finishReason":"STOP"}]}

"#,
        r#"data: {"candidates":[{"content":{"parts":[{"text":"完成"}]},"finishReason":"STOP"}]}

"#,
    );
    let declaration = &first["tools"][0]["functionDeclarations"][0];
    assert_eq!(declaration["name"], "get_time");
    assert_eq!(declaration["parametersJsonSchema"]["type"], "object");
    let parts = &edited["contents"][2]["parts"];
    assert_eq!(parts[0], next["contents"][2]["parts"][0]);
    assert_eq!(parts[0]["thoughtSignature"], "s");
    assert_eq!(parts[1], json!({"text":"修订","thoughtSignature":"t"}));
    assert_eq!(parts.as_array().unwrap().len(), 2);
    let results = &next["contents"][3]["parts"];
    assert_eq!(results[0]["functionResponse"]["id"], "a");
    assert!(results[0]["functionResponse"]["response"]["output"].is_string());
    assert!(results[1]["functionResponse"].get("id").is_none());
    assert!(results[1]["functionResponse"]["response"]["error"].as_str().unwrap().contains("一次就够"));
    assert_eq!(edited["contents"][3]["parts"], json!([results[0]]));
    assert_eq!(edited["contents"][4]["parts"], json!([{"text":"继续"}]));
    assert_eq!(edited["contents"].as_array().unwrap().len(), 5);
}
