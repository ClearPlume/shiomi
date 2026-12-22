use crate::error::{ConfigError, Error};

pub mod app;
pub mod catalog;
pub mod error;
pub mod flight;
pub mod model;
pub mod program;
mod prompt;
pub mod protocol;
pub mod provider;
pub mod request;
pub mod role;
pub mod store;
pub mod tool;

pub fn load_env() -> Result<(), Error> {
    match dotenvy::dotenv() {
        Ok(path) => {
            log::debug!("loaded env file from {}", path.display());
            Ok(())
        }
        Err(e) if e.not_found() => Ok(()),
        Err(e) => Err(Error::Config(ConfigError::ParseError(e))),
    }
}
