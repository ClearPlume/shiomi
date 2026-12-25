use super::*;
use crate::frontend::session::Executor;
use crate::frontend::tests::{program, session};
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers},
};
use shiomi::store::Opened;
use std::time::Duration;

fn settle(tui: &mut Tui<impl Fly>) {
    let start = Instant::now();
    while tui.session.busy() {
        assert!(start.elapsed() < Duration::from_secs(3));
        tui.poll_flight();
        std::thread::yield_now();
    }
}

#[test]
fn submission_that_cannot_start_restores_the_draft() {
    for typing_ahead in [false, true] {
        let (s, rx) = session(Opened::Live(program()));
        let mut tui = Tui::new(s);
        tui.textarea.insert_str("ground");
        press(&mut tui, [Enter]);
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap().1, "ground");
        if typing_ahead {
            tui.textarea.insert_str("下一条草稿");
            tui.textarea.select_all();
        }
        settle(&mut tui);
        let expected: &[&str] = if typing_ahead { &["ground", "", "下一条草稿"] } else { &["ground"] };
        assert_eq!(tui.textarea.lines(), expected);
        assert!(tui.session.program().launches.is_empty());
        assert!(screen(&mut tui).contains("grounded"));
    }
}

#[test]
fn think_list_and_direct_commands_do_not_send_messages() {
    use shiomi::request::Reasoning;
    let (s, rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    press(&mut tui, [Char('草'), Home, Char('/'), Char('t'), Char('h'), Enter]);
    assert!(matches!(tui.mode, Mode::Think(_)));
    assert!(screen(&mut tui).contains("Medium"));
    press(&mut tui, [Down, Down, Down, Enter]);
    assert_eq!(tui.session.reasoning(), Reasoning::Medium);
    assert_eq!(tui.textarea.lines(), ["草"]);
    press(&mut tui, [Home]);
    press(&mut tui, "/think wrong".chars().map(Char));
    press(&mut tui, [Enter]);
    assert!(screen(&mut tui).contains("无效的推理等级"));
    assert_eq!(tui.textarea.lines(), ["草"]);
    press(&mut tui, [Esc]);
    press(&mut tui, "/think max".chars().map(Char));
    press(&mut tui, [Enter]);
    assert_eq!(tui.session.reasoning(), Reasoning::Max);
    assert_eq!(tui.textarea.lines(), ["草"]);
    tui.textarea.clear();
    tui.textarea.insert_str("/think low");
    press(&mut tui, [Enter]);
    assert_eq!(tui.session.reasoning(), Reasoning::Low);
    tui.textarea.insert_str("/think wrong");
    press(&mut tui, [Enter]);
    assert_eq!(tui.textarea.lines(), ["/think wrong"]);
    assert!(rx.try_recv().is_err());
}

#[test]
fn selection_commands_preserve_draft_and_reject_running_or_started_sessions() {
    let (session, seen) = session(Opened::Live(program()));
    let mut tui = Tui::new(session);
    press(&mut tui, [Char('问'), Home, Char('/')]);
    let menu = screen(&mut tui);
    assert!(menu.contains("/model") && menu.contains("/preset"));
    press(&mut tui, "model".chars().map(Char));
    press(&mut tui, [Enter]);
    assert!(matches!(tui.mode, Mode::Model(_)));
    assert!(screen(&mut tui).contains("deepseek"));
    press(&mut tui, [Right]);
    assert!(screen(&mut tui).contains("google"));
    press(&mut tui, [Esc, Char('/')]);
    press(&mut tui, "preset unknown".chars().map(Char));
    press(&mut tui, [Enter]);
    assert!(screen(&mut tui).contains("找不到预设"));
    assert_eq!(tui.textarea.lines(), ["问"]);
    assert!(seen.try_recv().is_err());

    press(&mut tui, [Esc, Enter]);
    assert!(tui.session.busy());
    press(&mut tui, "/preset".chars().map(Char));
    press(&mut tui, [Enter]);
    assert!(matches!(tui.mode, Mode::Insert));
    assert!(screen(&mut tui).contains("响应尚未结束"));
    settle(&mut tui);
    press(&mut tui, "/model".chars().map(Char));
    press(&mut tui, [Enter]);
    assert!(matches!(tui.mode, Mode::Insert));
    assert!(screen(&mut tui).contains("已有历史的会话不能切换模型"));
    assert_eq!(tui.session.program().launches.len(), 1);
}

#[test]
fn empty_text_marker_is_display_only_and_editing_preserves_signature() {
    use shiomi::program::{
        content::Element,
        launch::{Burn, Launch},
    };
    use shiomi::protocol::StopReason;

    let mut history = program();
    history.launches.push(Launch {
        reasoning: Default::default(),
        environment: crate::frontend::tests::test_app().environment().unwrap(),
        model: "test".into(),
        directive: "问".into(),
        launched: Local::now(),
        trajectory: vec![Burn {
            served: None,
            output: vec![Element {
                content: Content::Text(String::new()),
                echo: Some("sig".into()),
            }],
            stop: StopReason::Stop,
            results: vec![],
        }],
        landing: Some((Landing::Stop, Local::now())),
    });
    let (s, rx) = session(Opened::Live(history));
    let mut tui = Tui::new(s);
    assert!(screen(&mut tui).contains("正文（无可见内容）"));
    press(&mut tui, [Esc, End, Enter]);
    assert!(matches!(&tui.mode, Mode::Edit(editor) if editor.lines() == [""]));
    press(&mut tui, [Char('改'), Enter]);
    assert!(!screen(&mut tui).contains("正文（无可见内容）"));
    press(&mut tui, [Char('续'), Enter]);
    settle(&mut tui);
    let (seen, _) = rx.try_recv().unwrap();
    let element = &seen[0]["trajectory"][0]["output"][0];
    assert_eq!(element["content"]["Text"], "改");
    assert_eq!(element["echo"], "sig");
}

#[test]
fn edit_then_continue_and_retry_from_the_keyboard() {
    let (s, rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| tui.render(f)).unwrap();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    for code in [Esc, Home, Char('r'), Char('i'), Char('问'), Enter] {
        tui.key(key(code));
    }
    settle(&mut tui);
    terminal.draw(|f| tui.render(f)).unwrap();
    let initial_view = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(initial_view.contains("思") && initial_view.contains("答"), "{initial_view}");
    assert_eq!(tui.messages.len(), 3);
    assert_eq!(tui.messages[2].content, "答案");
    assert_eq!(initial_view.matches("Agent / ").count(), 1);
    assert!(initial_view.replace(' ', "").contains("│思考"));
    assert_eq!(terminal.backend().buffer()[(0, 0)].fg, SKY_BLUE);
    assert_eq!(terminal.backend().buffer()[(2, 1)].fg, SKY_BLUE);
    assert_eq!(terminal.backend().buffer()[(2, 4)].fg, SAKURA_PINK);
    assert!(!initial_view.contains("<environment_context>"));
    press(&mut tui, [Esc, Home, Char('e')]);
    let view = screen(&mut tui);
    assert!(view.contains("<environment_context>") && view.contains("<cwd>"), "{view}");
    assert_eq!(tui.messages.len(), 3);
    press(&mut tui, [Enter]);
    assert!(matches!(&tui.mode, Mode::Edit(editor) if editor.lines() == ["问"]));
    press(&mut tui, [Esc, Char('e'), Char('i')]);
    for code in [Esc, Up, Enter] {
        tui.key(key(code));
    }
    assert!(tui.mode == Mode::Select);
    for code in [Down, Enter, Char('改'), Enter] {
        tui.key(key(code));
    }
    assert!(!tui.session.busy());
    assert_eq!(tui.messages.len(), 3);
    assert_eq!(tui.messages[1].content, "思考");
    assert_eq!(tui.messages[2].content, "答案改");
    assert_eq!(rx.try_iter().count(), 1);
    for code in [Char('续'), Enter] {
        tui.key(key(code));
    }
    settle(&mut tui);
    let (seen, question) = rx.try_recv().unwrap();
    assert_eq!(question, "续");
    let output = &seen[0]["trajectory"][0]["output"];
    assert_eq!(output[0]["content"]["Reasoning"], "思考");
    assert_eq!(output[0]["echo"], "sig");
    assert_eq!(output[1]["content"]["Text"], "答案改");
    for code in [Esc, Home, Enter, Char('改'), Enter] {
        tui.key(key(code));
    }
    settle(&mut tui);
    assert_eq!(rx.try_recv().unwrap(), (serde_json::json!([]), "问改".into()));
    for code in [Esc, Home, Char('r')] {
        tui.key(key(code));
    }
    settle(&mut tui);
    assert_eq!(rx.try_recv().unwrap(), (serde_json::json!([]), "问改".into()));
    assert_eq!(tui.session.program().launches.len(), 1);
}

#[test]
fn cancelled_preview_disappears_when_the_launch_lands() {
    let (s, _rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    tui.textarea.insert_str("abort");
    tui.key(KeyEvent::new(Enter, KeyModifiers::NONE));
    let start = Instant::now();
    while tui.messages.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(3));
        tui.poll_flight();
    }
    assert_eq!(tui.messages[1].content, "半截");
    assert!(tui.session.program().launches.is_empty());
    tui.key(KeyEvent::new(Esc, KeyModifiers::NONE));
    tui.key(KeyEvent::new(Enter, KeyModifiers::NONE));
    assert!(tui.mode == Mode::Select);
    tui.key(KeyEvent::new(Char('g'), KeyModifiers::CONTROL));
    settle(&mut tui);
    assert_eq!(tui.messages[1].content, "响应已中止");
    assert!(tui.session.program().launches[0].trajectory.is_empty());
}

#[test]
fn failed_request_shows_agent_without_creating_an_answer() {
    use shiomi::program::launch::Launch;
    let mut history = program();
    history.launches.push(Launch {
        reasoning: Default::default(),
        environment: crate::frontend::tests::test_app().environment().unwrap(),
        model: "m".into(),
        directive: "你是谁？".into(),
        launched: Local::now(),
        trajectory: vec![],
        landing: Some((Landing::Failed("402: depleted".into()), Local::now())),
    });
    let (s, rx) = session(Opened::Live(history));
    let mut tui = Tui::new(s);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| tui.render(f)).unwrap();
    let screen = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(screen.contains("Agent / "));
    assert!(screen.contains("✗ 402: depleted"));
    assert!(tui.messages[1].target.is_none());
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    tui.textarea.insert_str("下一问");
    tui.key(key(Enter));
    assert!(!tui.session.busy());
    assert_eq!(tui.textarea.lines().join("\n"), "下一问");
    assert!(matches!(&tui.hint, Some((msg, HintLevel::Warn, _)) if msg.contains("重试或编辑")));
    assert!(rx.try_recv().is_err());
    assert!(tui.session.program().launches[0].trajectory.is_empty());

    for code in [Esc, Home, Char('r')] {
        tui.key(key(code));
    }
    settle(&mut tui);
    assert_eq!(rx.try_recv().unwrap(), (serde_json::json!([]), "你是谁？".into()));
    assert!(tui.hint.is_none());
    tui.key(key(Char('i')));
    tui.key(key(Enter));
    settle(&mut tui);
    let (seen, question) = rx.try_recv().unwrap();
    assert_eq!(question, "下一问");
    assert!(!seen.to_string().contains("402"));
}

fn press(tui: &mut Tui<impl Fly>, keys: impl IntoIterator<Item = ratatui::crossterm::event::KeyCode>) {
    for key in keys {
        tui.key(KeyEvent::new(key, KeyModifiers::NONE));
    }
}

fn screen(tui: &mut Tui<impl Fly>) -> String {
    let mut terminal = Terminal::new(TestBackend::new(96, 24)).unwrap();
    terminal.draw(|f| tui.render(f)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>()
        .replace(' ', "")
}

fn wait_for_batch(tui: &mut Tui<impl Fly>) {
    let start = Instant::now();
    while tui.session.batch().is_none() {
        tui.poll_flight();
        assert!(tui.session.busy() && start.elapsed() < Duration::from_secs(4), "{}", screen(tui));
        std::thread::yield_now();
    }
}

#[test]
fn tools_and_approval_round_trip_through_messages() {
    use crate::frontend::tests::http::{Loopback, reply};
    use shiomi::{
        app::{Policy, Shiomi, approval::Choice},
        protocol::messages::Messages,
        tool::{Grant, Outcome, RegisteredTool, get_time::GetTime},
    };
    use std::{fs, net::TcpListener};
    const CALLS: &str = r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"proof"}}
data: {"type":"content_block_stop","index":0}
data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"a","name":"get_time","input":{}}}
data: {"type":"content_block_stop","index":1}
data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"b","name":"get_time","input":{}}}
data: {"type":"content_block_stop","index":2}
data: {"type":"content_block_start","index":3,"content_block":{"type":"tool_use","id":"c","name":"get_time","input":{}}}
data: {"type":"content_block_stop","index":3}
data: {"type":"content_block_start","index":4,"content_block":{"type":"tool_use","id":"d","name":"missing","input":{}}}
data: {"type":"content_block_stop","index":4}
data: {"type":"message_delta","delta":{"stop_reason":"tool_use"}}
"#;
    const END: &str = r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}
"#;
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        reply(&server, CALLS);
        reply(&server, CALLS);
        let next = reply(&server, &CALLS.replace("\"id\":\"", "\"id\":\"next-"));
        reply(&server, END);
        next
    });
    let home = std::env::temp_dir().join(format!("shiomi-tui-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let path = home.join("settings.toml");
    let app = Shiomi::open(home.clone(), vec![RegisteredTool::new(GetTime)]).unwrap();
    let craft = Loopback::new(app.clone(), Messages, address, "local");
    let mut tui = Tui::new(Session::open(Opened::Live(program()), Executor::ready(craft)).unwrap());
    press(&mut tui, "/tools".chars().map(Char));
    assert!(screen(&mut tui).contains("/tools"));
    fs::create_dir(&path).unwrap();
    press(&mut tui, [Enter, Char('e')]);
    assert!(matches!(tui.hint, Some((_, HintLevel::Error, _))));
    assert!(app.settings("get_time").enabled);
    fs::remove_dir(&path).unwrap();
    press(&mut tui, [Char('e'), Char('g'), Char('s')]);
    assert!(app.specs().is_empty());
    assert!(screen(&mut tui).contains(">get_time[]允许询问"));
    press(&mut tui, [Char('e'), Esc]);
    assert_eq!(app.specs().len(), 1);
    let saved = fs::read(&path).unwrap();
    press(&mut tui, [Char('x'), Enter, Char('草'), Home, Char('/'), Enter]);
    wait_for_batch(&mut tui);
    assert!(tui.mode == Mode::Tools);
    let view = screen(&mut tui);
    assert!(view.contains("只读") && view.contains("待审批3"), "{view}");
    press(&mut tui, [Char('s'), Char('g'), Char('e'), Esc]);
    assert!(tui.mode == Mode::Approve);
    assert_eq!(tui.selected, 2);
    assert!(screen(&mut tui).contains("│思考（无可见内容）"));
    assert_eq!(tui.textarea.lines(), ["草"]);
    assert_eq!(tui.session.overrides["get_time"], Policy::Ask);
    press(&mut tui, [Char('2'), Char('p'), Char('p')]);
    assert!(tui.session.batch().unwrap().overrides.is_empty());
    assert!(screen(&mut tui).contains("继承全局允许·自动允许"));
    tui.key(KeyEvent::new(Char('g'), KeyModifiers::CONTROL));
    settle(&mut tui);
    assert_eq!(tui.session.overrides["get_time"], Policy::Ask);
    let aborted = &tui.session.program().launches[0];
    assert!(matches!(aborted.landing, Some((Landing::Aborted, _))));
    let results = &aborted.trajectory[0].results;
    assert!(results[..3].iter().all(|r| matches!(r.outcome, Outcome::Aborted)));
    assert!(matches!(results[3].outcome, Outcome::Unresolved));

    fs::write(home.join("system/AGENTS.md"), "本轮").unwrap();
    fs::write(home.join("system/test.md"), "test").unwrap();
    press(&mut tui, [Enter, Char('/'), Char('s'), Enter]);
    wait_for_batch(&mut tui);
    let view = screen(&mut tui);
    assert!(view.contains("System只读") && view.contains("待审批3"), "{view}");
    press(&mut tui, [Down, Char('e'), Esc]);
    assert!(app.system_files().is_empty());
    assert!(tui.mode == Mode::Approve);
    fs::remove_file(home.join("system/test.md")).unwrap();
    fs::write(home.join("system/AGENTS.md"), "下一轮").unwrap();
    let first = tui.selected;
    press(&mut tui, [Enter, BackTab, Char('1')]);
    assert_eq!(tui.selected, first);
    press(&mut tui, [Tab, Char('2')]);
    assert_eq!(tui.selected, first);
    press(&mut tui, [Tab, Char('n')]);
    assert!(matches!(&tui.mode,Mode::Note(e) if !e.lines()[0].is_empty()));
    tui.key(KeyEvent::new(Char('a'), KeyModifiers::CONTROL));
    press(&mut tui, [Backspace, Enter]);
    assert!(matches!(tui.session.batch().unwrap().items[1].choice, Some(Choice::Deny(None))));
    press(
        &mut tui,
        [
            Char('n'),
            Char('否'),
            Enter,
            BackTab,
            Char('1'),
            Char('0'),
            Char('p'),
            Char('p'),
            Char(' '),
        ],
    );
    assert!(tui.session.batch().unwrap().verdicts().is_some());
    assert!(screen(&mut tui).contains("参数{}"));
    assert_eq!(tui.session.program().launches.len(), 1);
    press(&mut tui, [Enter]);
    settle(&mut tui);
    assert!(tui.session.overrides.is_empty());
    assert_eq!(fs::read(&path).unwrap(), saved);
    let trajectory = &tui.session.program().launches[1].trajectory;
    assert_eq!(trajectory.len(), 3);
    let history = (0..tui.messages.len())
        .flat_map(|i| tui.message_to_lines(i))
        .map(|l| l.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(history.matches("Agent / ").count(), 2);
    assert_eq!(history.matches("│ 思考（无可见内容）").count(), 3);
    assert!(matches!(&trajectory[0].output[0].content, Content::Reasoning(text) if text.is_empty()));
    let results = &trajectory[0].results;
    assert!(matches!(results[0].outcome, Outcome::Executed { grant: Grant::Policy, .. }));
    assert!(matches!(&results[1].outcome,Outcome::Denied(Some(n)) if n=="否"));
    assert!(matches!(results[2].outcome, Outcome::Executed { grant: Grant::Asked, .. }));
    assert!(matches!(trajectory[1].results[2].outcome, Outcome::Executed { grant: Grant::Policy, .. }));
    let request = worker.join().unwrap();
    assert_eq!(request["system"], "本轮");
    assert!(
        request["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["content"][0]["signature"] == "proof")
    );
    assert_eq!(app.briefing().unwrap(), "下一轮");
    let feedback = request["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(feedback["content"][1]["tool_use_id"], "b");
    assert!(feedback["content"][1]["content"].as_str().unwrap().contains("否"));
    press(&mut tui, [Char('/'), Enter, Char('e'), Esc, Esc, Up, Char(' ')]);
    assert!(screen(&mut tui).contains("结果"));
    fs::remove_file(home.join("system/AGENTS.md")).unwrap();
    fs::remove_dir(home.join("system")).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(home).unwrap();
}

#[test]
fn partial_arguments_are_indexed_and_browsing_stays_put() {
    let (s, _) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    screen(&mut tui);
    for index in [3, 7] {
        tui.preview(Delta::ToolCall {
            index,
            call: shiomi::tool::ToolCall {
                identity: index.to_string(),
                name: "read".into(),
                id: None,
                arguments: String::new(),
                description: None,
            },
        });
    }
    tui.preview(Delta::Arguments {
        index: 3,
        fragment: "partial".into(),
    });
    tui.bottom();
    press(&mut tui, [Esc, Home, Char(' ')]);
    let view = screen(&mut tui);
    assert!(view.contains("参数partial"));
    assert_eq!(view.matches("Agent/").count(), 1);
    assert!(tui.messages[1].tool.as_ref().unwrap().call.arguments.is_empty());
    tui.preview(Delta::Started {
        identity: "7".into(),
        position: 1,
        total: 2,
    });
    assert!(screen(&mut tui).contains("执行中1/2"));
}

#[test]
fn system_commands_preserve_the_draft_and_update_the_next_briefing() {
    use shiomi::{
        app::{Policy, Shiomi},
        tool::{RegisteredTool, get_time::GetTime},
    };
    use std::fs;
    let home = std::env::temp_dir().join(format!("shiomi-system-tui-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let dir = home.join("system");
    let settings = home.join("settings.toml");
    let app = Shiomi::open(home.clone(), vec![RegisteredTool::new(GetTime)]).unwrap();
    let (session, _rx) = crate::frontend::tests::session_with_app(Opened::Live(program()), app.clone());
    assert_eq!(app.briefing().unwrap().trim(), "");
    let mut tui = Tui::new(session);
    fs::write(dir.join("A.md"), "alpha").unwrap();
    fs::write(dir.join("B.md"), "beta").unwrap();
    press(&mut tui, [Char('草'), Home, Char('/')]);
    let menu = screen(&mut tui);
    assert!(menu.contains("/system") && menu.contains("/tools"));
    press(&mut tui, [Down, Tab, Char('e')]);
    tui.key(KeyEvent::new(Down, KeyModifiers::CONTROL));
    let view = screen(&mut tui);
    assert!(view.contains("›固定AGENTS.md") && view.contains("禁用A.md"), "{view}");
    assert!(!settings.exists());
    press(&mut tui, [Down, Enter]);
    assert!(screen(&mut tui).contains("alpha"));
    press(&mut tui, [Esc]);
    fs::create_dir(&settings).unwrap();
    press(&mut tui, [Char('e')]);
    assert!(matches!(tui.hint, Some((_, HintLevel::Error, _))));
    assert!(app.system_files().is_empty());
    assert!(screen(&mut tui).contains("›禁用A.md"));
    fs::remove_dir(&settings).unwrap();
    press(&mut tui, [Char('e'), Down, Char('e')]);
    tui.key(KeyEvent::new(Up, KeyModifiers::CONTROL));
    assert_eq!(app.system_files(), ["B.md", "A.md"]);
    assert!(app.briefing().unwrap().ends_with("beta\n\nalpha"));
    assert!(screen(&mut tui).contains("›1B.md"));
    press(&mut tui, [Esc, Char('/'), Char('t'), Enter, Char('g'), Esc, Char('/'), Char('s')]);
    assert!(!screen(&mut tui).contains("/tools"));
    press(&mut tui, [Enter, Down, Char('e')]);
    assert_eq!(app.system_files(), ["A.md"]);
    assert_eq!(fs::read_to_string(dir.join("B.md")).unwrap(), "beta");
    fs::write(dir.join("C.md"), "line\n".repeat(40) + "tail").unwrap();
    press(&mut tui, [Char('r'), Down, Enter, End]);
    assert!(screen(&mut tui).contains("tail"));
    press(&mut tui, [Esc, Esc]);
    assert_eq!(tui.textarea.lines(), ["草"]);
    assert!(tui.session.program().launches.is_empty());
    assert!(app.briefing().unwrap().ends_with("alpha"));
    let reopened = Shiomi::open(home.clone(), vec![]).unwrap();
    assert_eq!(reopened.settings("get_time").policy, Policy::Allow);
    assert_eq!(reopened.system_files(), ["A.md"]);
    assert!(reopened.briefing().unwrap().ends_with("alpha"));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn consecutive_tools_share_spacing_and_keep_selection_after_expansion() {
    use ratatui::style::Color;
    use shiomi::tool::{Grant, Outcome, ToolCall, ToolResult};
    let (s, _rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    tui.preview(Delta::Reasoning("之前".into()));
    for (index, path) in ["笔记.txt", "草稿.txt"].into_iter().enumerate() {
        let identity = index.to_string();
        let call = ToolCall {
            identity: identity.clone(),
            id: None,
            name: "read_file".into(),
            arguments: serde_json::json!({"path":path}).to_string(),
            description: None,
        };
        let mut result = ToolResult::new(
            &call,
            Outcome::Executed {
                grant: Grant::Asked,
                success: true,
                detail: "完整内容".into(),
            },
        );
        result.description = Some("读取 1–2 行".into());
        tui.preview(Delta::ToolCall { index, call });
        tui.preview(Delta::Prepared {
            identity,
            description: path.into(),
        });
        tui.preview(Delta::Finished(result));
    }
    tui.preview(Delta::Reasoning("之后".into()));
    tui.mode = Mode::Select;
    tui.selected = 1;
    let view = screen(&mut tui);
    assert!(view.contains("▎▸read_file笔记.txt→读取1–2行"), "{view}");
    assert!(!view.contains("成功") && !view.contains("本次允许"));
    assert_eq!(tui.offsets, [0, 3, 4, 6]);
    let lines = tui.message_to_lines(1);
    assert_eq!(lines[0].spans[2].style.fg, Some(Color::Cyan));
    assert_eq!(lines[0].spans.last().unwrap().style.fg, Some(Color::DarkGray));
    press(&mut tui, [Char(' ')]);
    let expanded = screen(&mut tui);
    assert_eq!(expanded.matches("read_file").count(), 2);
    assert!(expanded.contains("授权本次允许") && expanded.contains("结果完整内容"), "{expanded}");
    assert_eq!(tui.offsets, [0, 3, 7, 9]);
    tui.chat_area = Rect::new(0, 0, 19, 3);
    tui.selected = 2;
    tui.reveal();
    let line = &tui.message_to_lines(2)[0];
    assert!(line.width() <= 19 && line.to_string().ends_with('…'));
    assert!(tui.scroll_offset <= tui.offsets[2] && tui.offsets[2] < tui.scroll_offset + 3);
}

#[test]
fn startup_summary_is_only_visible_before_the_first_message() {
    let (session, seen) = session(Opened::Live(program()));
    let mut tui = Tui::new(session);
    tui.startup = vec![Line::from("模型目录 7/7")];
    assert!(screen(&mut tui).contains("模型目录7/7"));
    assert!(!screen(&mut tui).contains("工作目录"));
    let cwd = std::env::current_dir().unwrap();
    tui.session.set_cwd(&cwd).unwrap();
    let cwd_label = format!("工作目录{}", cwd.display()).replace(' ', "");
    assert!(screen(&mut tui).contains(&cwd_label));
    press(&mut tui, [Char('问'), Enter]);
    settle(&mut tui);
    let active = screen(&mut tui);
    assert!(!active.contains("模型目录"));
    assert!(active.contains(&cwd_label));
    let (history, directive) = seen.try_recv().unwrap();
    assert_eq!(directive, "问");
    assert_eq!(history, serde_json::json!([]));
}

#[test]
fn startup_without_a_model_keeps_the_draft_and_allows_browsing_settings() {
    let home = std::env::temp_dir().join(format!("shiomi-tui-no-model-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(home.join("system")).unwrap();
    let app = shiomi::app::Shiomi::open(home.clone(), vec![]).unwrap();
    let mut tui = Tui::new(crate::start(app, None, None).unwrap());
    assert!(screen(&mut tui).contains("未选择模型·Default"));
    assert!(screen(&mut tui).contains("未选择模型·未配置默认预设"));

    press(&mut tui, [Char('/'), Char('t'), Enter]);
    assert!(tui.mode == Mode::Tools);
    press(&mut tui, [Esc, Char('/'), Char('s'), Enter]);
    assert!(matches!(tui.mode, Mode::System(_)));
    press(&mut tui, [Esc, Char('问'), Enter]);
    assert_eq!(tui.textarea.lines(), ["问"]);
    assert!(tui.hint.as_ref().unwrap().0.contains("未配置默认预设"));
    assert!(tui.messages.is_empty());
    assert!(tui.session.program().binding.is_none());
    assert!(tui.session.program().launches.is_empty());
    assert!(!tui.session.busy());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn think_cannot_change_a_running_launch_from_the_list_or_directly() {
    let (s, _rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s);
    let initial = tui.session.reasoning();
    press(&mut tui, [Char('问'), Enter]);
    assert!(tui.session.busy());
    press(&mut tui, "/think".chars().map(Char));
    press(&mut tui, [Enter, Down, Enter]);
    assert!(screen(&mut tui).contains("响应尚未结束"));
    assert_eq!(tui.session.reasoning(), initial);
    press(&mut tui, [Esc]);
    press(&mut tui, "/think max".chars().map(Char));
    press(&mut tui, [Enter]);
    assert_eq!(tui.session.reasoning(), initial);
    settle(&mut tui);
    assert_eq!(tui.session.program().launches[0].reasoning, initial);
}

#[test]
fn think_changes_future_launches_without_rewriting_the_preset() {
    use shiomi::{app::Shiomi, request::Reasoning};
    use std::fs;

    let home = std::env::temp_dir().join(format!("shiomi-tui-think-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let settings = home.join("settings.toml");
    let original = r#"default_preset = "flash"
[presets.flash]
provider = "deepseek"
model = "deepseek-flash"
reasoning = "low"
"#;
    fs::write(&settings, original).unwrap();
    let app = Shiomi::open(home.clone(), vec![]).unwrap();
    let (mut session, _rx) = crate::frontend::tests::session_with_app(Opened::Live(program()), app);
    session.set_reasoning(Reasoning::Low).unwrap();
    let mut tui = Tui::new(session);
    press(&mut tui, [Char('问'), Enter]);
    settle(&mut tui);
    press(&mut tui, "/think max".chars().map(Char));
    press(&mut tui, [Enter, Char('续'), Enter]);
    settle(&mut tui);
    let launches = &tui.session.program().launches;
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].reasoning, Reasoning::Low);
    assert_eq!(launches[1].reasoning, Reasoning::Max);
    assert_eq!(fs::read_to_string(settings).unwrap(), original);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn title_shows_the_current_user_reasoning_level_with_the_model() {
    use shiomi::request::Reasoning;

    let (session, _seen) = session(Opened::Live(program()));
    let mut tui = Tui::new(session);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    for (reasoning, label) in [(Reasoning::Default, "Default"), (Reasoning::Medium, "Medium"), (Reasoning::None, "None")] {
        tui.session.set_reasoning(reasoning).unwrap();
        terminal.draw(|frame| tui.render(frame)).unwrap();
        let title = terminal.backend().buffer().content[..80]
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(title.ends_with(&format!("m via v · {label}")), "{title}");
    }
}
