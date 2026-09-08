use crate::error::{ConfigError, Error};

pub mod error;
pub mod model;
pub mod prompt;
pub mod protocol;
pub mod provider;
pub mod request;
pub mod response;
pub mod role;
pub mod stream;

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
