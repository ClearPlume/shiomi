mod frontend;

use crate::frontend::one_shot::OneShot;
use crate::frontend::relay::Relay;
use crate::frontend::session::{Fly, Session};
use crate::frontend::tui::Tui;
use clap::{Parser, ValueEnum};
use shiomi::error::{ConfigError, Error};
use shiomi::flight::{Craft, Pilot};
use shiomi::model::DeepSeek;
use shiomi::program::launch::Launch;
use shiomi::program::Program;
use shiomi::protocol::messages::Messages;
use shiomi::protocol::{Protocol, Serves};
use shiomi::provider::ModelFor;
use shiomi::provider::deepseek::DS;
use shiomi::request::Reasoning;
use shiomi::store::Opened;
use shiomi::{prompt, store};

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

    let agent_name = std::env::var("AGENT_NAME").map_err(|_| Error::Config(ConfigError::NotSet("AGENT_NAME")))?;

    let cli = Cli::parse();
    let reasoning = cli.reasoning;

    launch(cli.shell, Messages, DS, DeepSeek::Flash, reasoning, agent_name)
}

fn launch<Pv, M, P>(shell: Shell, protocol: P, provider: Pv, model: M, reasoning: Reasoning, agent_name: String) -> Result<(), Error>
where
    Pv: Serves<P> + Send + Sync + 'static,
    M: ModelFor<Pv> + Into<&'static str> + Copy + Send + Sync + 'static,
    P: Protocol + Send + Sync + 'static,
{
    let path = None;
    let craft = Craft::new(protocol, provider, model, reasoning, vec![]);
    let briefing = prompt::briefing()?;

    let opened = match path {
        Some(path) => store::open()?,
        None => Opened::Live(Program::new(craft.binding(), briefing)),
    };

    let session = Session::open(opened, craft);

    match shell {
        Shell::OneShot => OneShot::new(move |messages| provider.call::<P, _>(model, reasoning, messages)).run()?,
        Shell::Tui => {
            Tui::new(Pv::NAME, model.into(), agent_name, move |messages| {
                provider.call::<P, _>(model, reasoning, messages)
            })
            .run()?;
        }
    }

    Ok(())
}

impl<P, Pv, M> Fly for Craft<P, Pv, M>
where
    P: Protocol + Send + Sync + 'static,
    Pv: Serves<P> + Send + Sync + 'static,
    M: ModelFor<Pv> + Send + Sync + 'static,
{
    fn fly<T: Pilot>(&self, program: &Program, directive: String, pilot: &T) -> Result<Launch, Error> {
        self.fly(program, directive, pilot)
    }
}
