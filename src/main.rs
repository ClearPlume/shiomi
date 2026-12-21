mod frontend;

use crate::frontend::one_shot::OneShot;
use crate::frontend::session::{Fly, Session};
use crate::frontend::tui::Tui;
use clap::{Parser, ValueEnum};
use shiomi::error::Error;
use shiomi::flight::{Craft, Pilot};
use shiomi::model::DeepSeek;
use shiomi::program::Program;
use shiomi::program::launch::Environment;
use shiomi::program::launch::Launch;
use shiomi::protocol::messages::Messages;
use shiomi::protocol::{Protocol, Serves};
use shiomi::provider::ModelFor;
use shiomi::provider::deepseek::DS;
use shiomi::request::Reasoning;
use shiomi::store::Opened;
use shiomi::tool::{RegisteredTool, get_time::GetTime};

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

    /// Session working directory (defaults to the agent home).
    #[arg(long)]
    cwd: Option<std::path::PathBuf>,

    #[arg(value_enum, default_value_t = Reasoning::Low)]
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
    let reasoning = cli.reasoning;

    launch(cli.shell, Messages, DS, DeepSeek::Flash, reasoning, cli.cwd)
}

fn launch<Pv, M, P>(
    shell: Shell,
    protocol: P,
    provider: Pv,
    model: M,
    reasoning: Reasoning,
    cwd: Option<std::path::PathBuf>,
) -> Result<(), Error>
where
    Pv: Serves<P> + Send + Sync + 'static,
    M: ModelFor<Pv> + Send + Sync + 'static,
    P: Protocol + Send + Sync + 'static,
{
    let app = shiomi::app::Shiomi::from_env(vec![RegisteredTool::new(GetTime)])?;
    let agent_name = app.name().to_owned();
    let craft = Craft::new(protocol, provider, model, reasoning, app);
    let program = craft.app().new_program(craft.binding())?;

    let mut session = Session::open(Opened::Live(program), craft)?;
    if let Some(cwd) = cwd {
        session.set_cwd(&cwd)?;
    }
    match shell {
        Shell::OneShot => OneShot::new(session).run(),
        Shell::Tui => Tui::new(session, agent_name).run(),
    }
}

impl<P, Pv, M> Fly for Craft<P, Pv, M>
where
    P: Protocol + Send + Sync + 'static,
    Pv: Serves<P> + Send + Sync + 'static,
    M: ModelFor<Pv> + Send + Sync + 'static,
{
    fn app(&self) -> shiomi::app::Shiomi {
        self.app().clone()
    }
    fn fly<T: Pilot>(&self, program: &Program, directive: String, environment: Environment, pilot: &T) -> Result<Launch, Error> {
        self.fly(program, directive, environment, pilot)
    }
}
