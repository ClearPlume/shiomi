use crate::error::{ConfigError, Error};

pub mod anthropic;
pub mod deepseek;
pub mod google;
pub mod open_ai;
pub mod open_router;
pub mod x_ai;
pub mod xiaomi;

pub trait Provider: Sized {
    const NAME: &'static str;
    const KEY_ENV: &'static str;

    fn key(&self) -> Result<String, Error> {
        let key = std::env::var(Self::KEY_ENV).map_err(|_| Error::Config(ConfigError::NotSet(Self::KEY_ENV)))?;
        let key = key.trim();

        if key.is_empty() {
            return Err(ConfigError::NotSet(Self::KEY_ENV).into());
        }
        if key.bytes().any(|b| b.is_ascii_control()) {
            return Err(ConfigError::Malformed(Self::KEY_ENV).into());
        }

        Ok(key.to_string())
    }
}

pub trait ModelFor<P: Provider> {
    fn name(&self) -> &'static str;
}
