mod frontend;

use crate::frontend::one_shot::OneShot;
use crate::frontend::session::{Fly, Session};
use crate::frontend::tui::Tui;
use clap::{Parser, ValueEnum};
use shiomi::engine::Engine;
use shiomi::error::Error;
use shiomi::flight::{Craft, Pilot};
use shiomi::program::Program;
use shiomi::program::launch::Environment;
use shiomi::program::launch::Launch;
use shiomi::provider::ProviderId;
use shiomi::request::Reasoning;
use shiomi::store::Opened;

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

    #[arg(value_enum, default_value_t = Reasoning::Default)]
    reasoning: Reasoning,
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
            let app = frontend::preflight::one_shot(home)?;
            OneShot::new(start(app, cli.reasoning, cli.cwd)?).run()
        }
        Shell::Tui => ratatui::run(|terminal| {
            let Some(frontend::preflight::Ready { app, summary }) = frontend::preflight::tui(terminal, home)? else {
                return Ok(());
            };
            let mut tui = Tui::new(start(app, cli.reasoning, cli.cwd)?);
            tui.main_loop(terminal, summary)
        }),
    }
}

fn start(app: shiomi::app::Shiomi, reasoning: Reasoning, cwd: Option<std::path::PathBuf>) -> Result<Session<impl Fly>, Error> {
    let catalogs = app.catalogs().ok_or_else(|| Error::Session("尚未加载模型目录".into()))?;
    let engine = Engine::resolve(catalogs, ProviderId::DeepSeek, "deepseek-flash", None)?;
    let craft = Craft::new(engine, app);
    session(craft.binding(), craft, reasoning, cwd)
}

fn session<F: Fly>(
    binding: shiomi::program::Binding,
    fly: F,
    reasoning: Reasoning,
    cwd: Option<std::path::PathBuf>,
) -> Result<Session<F>, Error> {
    let mut session = Session::open(Opened::Live(Program::new(binding)), fly)?;
    session.set_reasoning(reasoning)?;
    if let Some(cwd) = cwd {
        session.set_cwd(&cwd)?;
    }
    Ok(session)
}

impl Fly for Craft {
    fn app(&self) -> shiomi::app::Shiomi {
        self.app().clone()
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
        assert_eq!(cli.reasoning, Reasoning::Default);
        let explicit = Cli::try_parse_from(["shiomi", shell, "none"]).unwrap();
        assert_eq!(explicit.reasoning, Reasoning::None);
    }
}
