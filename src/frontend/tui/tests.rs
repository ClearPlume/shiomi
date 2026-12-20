use super::*;
use crate::frontend::tests::{Mock, program, session};
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers},
};
use shiomi::store::Opened;
use std::time::Duration;

fn settle(tui: &mut Tui<Mock>) {
    let start = Instant::now();
    while tui.session.busy() {
        assert!(start.elapsed() < Duration::from_secs(3));
        tui.poll_flight();
        std::thread::yield_now();
    }
}

#[test]
fn edit_then_continue_and_retry_from_the_keyboard() {
    let (s, rx) = session(Opened::Live(program()));
    let mut tui = Tui::new(s, "agent".into());
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| tui.render(f)).unwrap();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    for code in [Esc, Home, Char('r'), Char('i'), Char('问'), Enter] {
        tui.key(key(code));
    }
    settle(&mut tui);
    terminal.draw(|f| tui.render(f)).unwrap();
    let screen = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(screen.contains("思") && screen.contains("答"), "{screen}");
    assert_eq!(tui.messages.len(), 3);
    assert_eq!(tui.messages[2].content, "答案");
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
    let mut tui = Tui::new(s, "agent".into());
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
        model: "m".into(),
        directive: "你是谁？".into(),
        launched: Local::now(),
        trajectory: vec![],
        landing: Some((Landing::Failed("402: depleted".into()), Local::now())),
    });
    let (s, rx) = session(Opened::Live(history));
    let mut tui = Tui::new(s, "Sakura".into());
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| tui.render(f)).unwrap();
    let screen = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(screen.contains("Sakura / "));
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
