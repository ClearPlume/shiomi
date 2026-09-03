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
use crate::model::DeepSeek;
use crate::provider::Provider;
use crate::provider::open_router::OpenRouter;
use crate::request::Reasoning;
use clap::Parser;

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}

#[derive(Parser)]
struct Cli {
    #[arg(value_enum, default_value_t = Reasoning::Low)]
    reasoning: Reasoning,
}

fn run() -> Result<(), Error> {
    match dotenvy::dotenv() {
        Ok(path) => log::debug!("loaded env file from {}", path.display()),
        Err(e) if e.not_found() => {}
        Err(e) => return Err(Error::Config(ConfigError::ParseError(e))),
    };
    env_logger::init();

    let cli = Cli::parse();
    let reasoning = cli.reasoning;

    OneShot::new(move |messages| OpenRouter.call(DeepSeek::Pro, reasoning, messages)).run()?;

    Ok(())
}
