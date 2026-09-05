mod error;
mod frontend;
mod model;
mod prompt;
mod protocol;
mod provider;
mod request;
mod role;
mod stream;

use crate::error::{ConfigError, Error};
use crate::frontend::one_shot::OneShot;
use crate::frontend::tui::Tui;
use crate::model::DeepSeek;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::{Protocol, Serves};
use crate::provider::ModelFor;
use crate::provider::deepseek::DS;
use crate::request::Reasoning;
use clap::{Parser, ValueEnum};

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
    match dotenvy::dotenv() {
        Ok(path) => log::debug!("loaded env file from {}", path.display()),
        Err(e) if e.not_found() => {}
        Err(e) => return Err(Error::Config(ConfigError::ParseError(e))),
    };
    env_logger::init();

    let agent_name = std::env::var("AGENT_NAME").map_err(|_| Error::Config(ConfigError::NotSet("AGENT_NAME")))?;

    let cli = Cli::parse();
    let reasoning = cli.reasoning;

    launch::<_, _, ChatCompletions>(cli.shell, DS, DeepSeek::Flash, reasoning, agent_name)
}

fn launch<Pv, M, P>(shell: Shell, provider: Pv, model: M, reasoning: Reasoning, agent_name: String) -> Result<(), Error>
where
    Pv: Serves<P> + Send + Sync + 'static,
    M: ModelFor<Pv> + Into<&'static str> + Copy + Send + Sync + 'static,
    P: Protocol,
{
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
