use crate::error::{ConfigError, Error};
use crate::prompt::system;
use crate::protocol::{Protocol, Serves, json};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;
use std::io::BufReader;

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

    fn call<P: Protocol, M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error>
    where
        Self: Serves<P>,
    {
        let url = Self::url(model.name());
        let key = self.key()?;
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        let request = P::request(model.name(), reasoning, chat);

        log::debug!("request sent: {} with {}", Self::NAME, model.name());

        if log::log_enabled!(log::Level::Trace) {
            log::trace!("{}", json::to_string(&request)?)
        }

        let response = ureq::post(url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("Authorization", format!("Bearer {key}"))
            .content_type("application/json")
            .send_json(request)?;

        log::debug!("response: {}", response.status());
        log::trace!("{:#?}", response.headers());
        log::trace!("{:#?}", response.body());

        Ok(StreamBody::new(BufReader::new(response.into_body().into_reader()), P::extract))
    }
}

pub trait ModelFor<P: Provider> {
    fn name(&self) -> &'static str;
}
