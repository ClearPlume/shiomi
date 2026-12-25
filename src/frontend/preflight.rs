use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::prelude::{Color, Line, Stylize};
use ratatui::widgets::{Paragraph, Wrap};
use shiomi::app::{
    Shiomi,
    preflight::{Preflight, Progress},
};
use shiomi::catalog::{CatalogReport, ProviderId};
use shiomi::error::Error;
use shiomi::program::launch::Environment;
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

const PROVIDERS: [(ProviderId, &str); 7] = [
    (ProviderId::DeepSeek, "DeepSeek"),
    (ProviderId::Google, "Google"),
    (ProviderId::OpenAI, "OpenAI"),
    (ProviderId::OpenRouter, "OpenRouter"),
    (ProviderId::Anthropic, "Anthropic"),
    (ProviderId::XAI, "xAI"),
    (ProviderId::Xiaomi, "Xiaomi"),
];

fn detail(report: &CatalogReport) -> String {
    let detail = match (report.count, &report.error) {
        (Some(n), None) => format!("{n} 个模型"),
        (Some(n), Some(e)) => format!("使用缓存 · {n} 个模型 · {e}"),
        (None, Some(e)) => format!("不可用 · {e}"),
        (None, None) => "不可用".into(),
    };
    match &report.credential_error {
        Some(error) if report.error.as_ref() != Some(error) => format!("{detail} · 无法发送请求 · {error}"),
        _ => detail,
    }
}

fn has_issue(report: &CatalogReport) -> bool {
    report.error.is_some() || report.credential_error.is_some()
}

fn settings_status(created_template: bool) -> &'static str {
    if created_template { "已创建模板" } else { "已读取配置" }
}

fn cwd_display(environment: &Environment) -> String {
    if environment.cwd == environment.home {
        "同实例目录".into()
    } else {
        environment.cwd.display().to_string()
    }
}

pub fn one_shot(home: PathBuf, cwd: Option<PathBuf>) -> Result<(Shiomi, Environment), Error> {
    let interactive = std::io::stderr().is_terminal();
    let reports = Mutex::new(Vec::new());
    let total = PROVIDERS.len();
    eprintln!("Preflight");
    let ready = Preflight::run(home, cwd.as_deref(), shiomi::tool::builtins(), |event| match event {
        Progress::Configured {
            environment,
            created_template,
        } => {
            eprintln!(
                "  ✓ {} · {}",
                settings_status(created_template),
                environment.home.join("settings.toml").display()
            );
            eprintln!("  ✓ 工作目录 · {}", cwd_display(&environment));
        }
        Progress::SystemReady => {
            eprintln!("  ✓ 系统指令入口");
            if interactive {
                eprint!("  … 模型目录  0/{total}");
            }
        }
        Progress::Catalog(report) => {
            let mut reports = reports.lock().unwrap();
            reports.push(report);
            if interactive {
                eprint!("\r  … 模型目录  {}/{total}", reports.len());
            }
        }
    })?;
    if interactive {
        eprint!("\r");
    }
    eprintln!("{}", one_shot_summary(&reports.into_inner().unwrap()));
    Ok(ready)
}

fn one_shot_summary(reports: &[CatalogReport]) -> String {
    let mark = if reports.iter().any(has_issue) { "!" } else { "✓" };
    let mut lines = vec![format!("  {mark} 模型目录  {}/{}", reports.len(), PROVIDERS.len())];
    for report in reports {
        let mark = if has_issue(report) { "!" } else { "✓" };
        let name = PROVIDERS.iter().find(|(id, _)| *id == report.provider).unwrap().1;
        lines.push(format!("    {mark} {name:<12} {}", detail(report)));
    }
    lines.push("✓ Preflight 完成".into());
    lines.join("\n")
}

#[derive(Default)]
struct Screen {
    configuration: Option<(Environment, bool)>,
    system: bool,
    reports: BTreeMap<ProviderId, CatalogReport>,
}

impl Screen {
    fn update(&mut self, event: Progress) {
        match event {
            Progress::Configured {
                environment,
                created_template,
            } => self.configuration = Some((environment, created_template)),
            Progress::SystemReady => self.system = true,
            Progress::Catalog(report) => {
                self.reports.insert(report.provider, report);
            }
        }
    }

    fn lines(&self, tick: usize) -> Vec<Line<'static>> {
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"][tick % 10].cyan();
        let done = "✓".green();
        let pending = "·".dark_gray();
        let mut rows = vec![
            Line::from(vec![
                "Shiomi".fg(Color::Rgb(125, 195, 255)).bold(),
                "  —  ".dark_gray(),
                "Preflight".bold(),
            ]),
            Line::default(),
        ];
        if let Some((environment, created_template)) = &self.configuration {
            rows.push(Line::from(vec![
                "  ".into(),
                done.clone(),
                format!(" {}  ", settings_status(*created_template)).into(),
                environment.home.join("settings.toml").display().to_string().cyan(),
            ]));
            rows.push(Line::from(vec![
                "  ".into(),
                done.clone(),
                " 工作目录  ".into(),
                cwd_display(environment).cyan(),
            ]));
        } else {
            rows.push(Line::from(vec!["  ".into(), spinner.clone(), " 实例配置".into()]));
        }
        rows.push(Line::from(vec![
            "  ".into(),
            if self.system {
                done.clone()
            } else if self.configuration.is_some() {
                spinner.clone()
            } else {
                pending.clone()
            },
            " 系统指令入口".into(),
        ]));
        let count = self.reports.len();
        let total = PROVIDERS.len();
        let mark = if !self.system {
            pending
        } else if count < total {
            spinner.clone()
        } else if self.reports.values().any(has_issue) {
            "!".yellow()
        } else {
            done.clone()
        };
        rows.push(Line::from(vec![
            "  ".into(),
            mark,
            " 模型目录  ".bold(),
            format!("{count}/{total}").cyan(),
        ]));
        if self.system {
            for (i, (id, name)) in PROVIDERS.iter().enumerate() {
                let branch = if i + 1 == total { "    └─ " } else { "    ├─ " };
                let (mark, status) = match self.reports.get(id) {
                    None => (spinner.clone(), "加载中…".dark_gray()),
                    Some(report) if has_issue(report) => ("!".yellow(), detail(report).yellow()),
                    Some(report) => (done.clone(), detail(report).green()),
                };
                rows.push(Line::from(vec![branch.dark_gray(), mark, format!(" {name:<12} ").into(), status]));
            }
        }
        rows
    }
}

pub struct Ready {
    pub app: Shiomi,
    pub environment: Environment,
    pub summary: Vec<Line<'static>>,
}

pub fn tui(terminal: &mut DefaultTerminal, home: PathBuf, cwd: Option<PathBuf>) -> Result<Option<Ready>, Error> {
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        Preflight::run(home, cwd.as_deref(), shiomi::tool::builtins(), |progress| {
            let _ = tx.send(progress);
        })
    });
    let mut screen = Screen::default();
    let mut tick = 0;
    loop {
        terminal.draw(|frame| frame.render_widget(Paragraph::new(screen.lines(tick)).wrap(Wrap { trim: false }), frame.area()))?;
        tick += 1;
        match rx.recv_timeout(Duration::from_millis(90)) {
            Ok(event) => screen.update(event),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let (app, environment) = worker.join().unwrap()?;
                let summary = screen.lines(tick).into_iter().skip(1).collect();
                return Ok(Some(Ready { app, environment, summary }));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if event::poll(Duration::ZERO)?
            && let Event::Key(key) = event::read()?
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && key.code == KeyCode::Char('c')
        {
            return Ok(None);
        }
    }
}

#[test]
fn progress_groups_providers_and_keeps_order_when_results_race() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut screen = Screen::default();
    let home = PathBuf::from("example-home");
    screen.update(Progress::Configured {
        environment: Environment { cwd: home.clone(), home },
        created_template: false,
    });
    screen.update(Progress::SystemReady);
    screen.update(Progress::Catalog(CatalogReport {
        provider: ProviderId::Xiaomi,
        count: None,
        error: Some("未配置".into()),
        credential_error: Some("未配置".into()),
    }));
    screen.update(Progress::Catalog(CatalogReport {
        provider: ProviderId::Google,
        count: Some(2),
        error: Some("超时".into()),
        credential_error: None,
    }));
    screen.update(Progress::Catalog(CatalogReport {
        provider: ProviderId::DeepSeek,
        count: Some(0),
        error: None,
        credential_error: None,
    }));
    screen.update(Progress::Catalog(CatalogReport {
        provider: ProviderId::OpenRouter,
        count: Some(490),
        error: None,
        credential_error: Some("api_key 未配置".into()),
    }));
    let mut terminal = Terminal::new(TestBackend::new(90, 16)).unwrap();
    terminal
        .draw(|frame| frame.render_widget(Paragraph::new(screen.lines(0)), frame.area()))
        .unwrap();
    let lines: Vec<String> = terminal
        .backend()
        .buffer()
        .content
        .chunks(90)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>().replace(' ', ""))
        .collect();
    assert!(lines[2].contains("已读取配置example-home") && lines[2].contains("settings.toml"));
    assert!(lines[3].contains("工作目录同实例目录"));
    assert!(lines[5].contains("模型目录4/7"));
    assert!(lines[6].contains("├─✓DeepSeek0个模型"));
    assert!(lines[7].contains("├─!Google使用缓存·2个模型·超时"));
    assert!(lines[8].contains("OpenAI加载中"));
    assert!(lines[9].contains("OpenRouter490个模型·无法发送请求·api_key未配置"));
    assert!(lines[12].contains("└─!Xiaomi不可用·未配置"));

    let cwd = std::env::current_dir().unwrap();
    screen.update(Progress::Configured {
        environment: Environment {
            cwd: cwd.clone(),
            home: cwd.join("instance"),
        },
        created_template: true,
    });
    let lines = screen.lines(0);
    assert!(lines[2].to_string().contains("已创建模板"));
    assert!(lines[3].to_string().contains(cwd.to_str().unwrap()));
}

#[test]
fn one_shot_marks_the_catalog_and_ends_after_the_last_provider() {
    let mut reports: Vec<_> = PROVIDERS
        .into_iter()
        .map(|(provider, _)| CatalogReport {
            provider,
            count: Some(1),
            error: None,
            credential_error: None,
        })
        .collect();
    let summary = one_shot_summary(&reports);
    assert!(summary.starts_with("  ✓ 模型目录  7/7\n    ✓ DeepSeek"));
    assert!(summary.ends_with("1 个模型\n✓ Preflight 完成"));
    assert!(!summary.contains('\r'));
    reports[0].error = Some("超时".into());
    let summary = one_shot_summary(&reports);
    assert!(summary.starts_with("  ! 模型目录  7/7\n    ! DeepSeek"));
    assert!(summary.contains("使用缓存"));
    assert!(summary.ends_with("✓ Preflight 完成"));
}
