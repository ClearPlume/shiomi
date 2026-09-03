use crate::error::{ConfigError, Error};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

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
        std::env::var(Self::KEY_ENV).map_err(|_| Error::Config(ConfigError::NotSet(Self::KEY_ENV)))
    }

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error>;
}

pub trait ModelFor<P: Provider> {
    fn name(&self) -> &'static str;
}
