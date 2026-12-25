mod frontend;

use crate::frontend::one_shot::OneShot;
use crate::frontend::session::{Fly, Session};
use crate::frontend::tui::Tui;
use clap::{Parser, ValueEnum};
use shiomi::error::Error;
use shiomi::flight::{Craft, Pilot};
use shiomi::program::launch::Environment;
use shiomi::program::launch::Launch;
use shiomi::program::{Binding, Program};
use shiomi::request::Reasoning;

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}

#[derive(Parser)]
struct Cli {
    #[arg(value_enum)]
    shell: Shell,

    /// Instance directory (defaults to ~/.shiomi).
    #[arg(long)]
    home: Option<std::path::PathBuf>,

    /// Session working directory (defaults to the agent home).
    #[arg(long)]
    cwd: Option<std::path::PathBuf>,

    /// Optional reasoning level overriding the startup preset.
    #[arg(value_enum)]
    reasoning: Option<Reasoning>,
}

#[derive(Clone, ValueEnum)]
enum Shell {
    OneShot,
    Tui,
}

fn run() -> Result<(), Error> {
    shiomi::load_env()?;
    env_logger::init();

    let cli = Cli::parse();
    let home = shiomi::app::Shiomi::resolve_home(cli.home)?;
    match cli.shell {
        Shell::OneShot => {
            let (app, environment) = frontend::preflight::one_shot(home, cli.cwd)?;
            OneShot::new(start(app, cli.reasoning, Some(environment.cwd))?).run()
        }
        Shell::Tui => ratatui::run(|terminal| {
            let Some(frontend::preflight::Ready { app, environment, summary }) = frontend::preflight::tui(terminal, home, cli.cwd)? else {
                return Ok(());
            };
            let mut tui = Tui::new(start(app, cli.reasoning, Some(environment.cwd))?);
            tui.main_loop(terminal, summary)
        }),
    }
}

fn start(app: shiomi::app::Shiomi, reasoning: Option<Reasoning>, cwd: Option<std::path::PathBuf>) -> Result<Session<Craft>, Error> {
    let preset = app.default_preset();
    let mut session = Session::unselected(app.clone(), preset.as_ref().err().map(ToString::to_string))?;
    if let Ok(preset) = preset {
        session.select(preset.engine, startup_reasoning(reasoning, preset.reasoning))?;
    }
    if let Some(cwd) = cwd {
        session.set_cwd(&cwd)?;
    }
    Ok(session)
}

fn startup_reasoning(explicit: Option<Reasoning>, configured: Reasoning) -> Reasoning {
    explicit.unwrap_or(configured)
}

impl Fly for Craft {
    fn from_engine(engine: shiomi::engine::Engine, app: shiomi::app::Shiomi) -> Result<Self, Error> {
        Ok(Craft::new(engine, app))
    }

    fn app(&self) -> shiomi::app::Shiomi {
        self.app().clone()
    }
    fn binding(&self) -> Binding {
        self.binding()
    }
    fn fly<T: Pilot>(
        &self,
        program: &Program,
        directive: String,
        environment: Environment,
        reasoning: Reasoning,
        pilot: &T,
    ) -> Result<Launch, Error> {
        self.fly(program, directive, environment, reasoning, pilot)
    }
}

#[test]
fn home_and_cwd_are_independent_for_both_frontends() {
    for shell in ["tui", "one-shot"] {
        let cli = Cli::try_parse_from(["shiomi", "--home", "instance", shell, "--cwd", "project"]).unwrap();
        assert_eq!(cli.home.as_deref(), Some(std::path::Path::new("instance")));
        assert_eq!(cli.cwd.as_deref(), Some(std::path::Path::new("project")));
        let cli = Cli::try_parse_from(["shiomi", shell, "--home", "instance"]).unwrap();
        assert_eq!(cli.home.as_deref(), Some(std::path::Path::new("instance")));
        assert!(cli.cwd.is_none());
        assert_eq!(cli.reasoning, None);
        let explicit = Cli::try_parse_from(["shiomi", shell, "none"]).unwrap();
        assert_eq!(explicit.reasoning, Some(Reasoning::None));
        let explicit_default = Cli::try_parse_from(["shiomi", shell, "default"]).unwrap();
        assert_eq!(explicit_default.reasoning, Some(Reasoning::Default));
    }
}

#[test]
fn positional_reasoning_overrides_the_preset_even_when_explicitly_default() {
    for shell in ["tui", "one-shot"] {
        let resolve = |args: &[&str], configured| {
            let cli = Cli::try_parse_from(["shiomi", shell].into_iter().chain(args.iter().copied())).unwrap();
            startup_reasoning(cli.reasoning, configured)
        };
        assert_eq!(resolve(&[], Reasoning::Max), Reasoning::Max);
        assert_eq!(resolve(&["default"], Reasoning::Max), Reasoning::Default);
        assert_eq!(resolve(&["none"], Reasoning::Max), Reasoning::None);
        assert_eq!(resolve(&[], Reasoning::Default), Reasoning::Default);
    }
}
