use crate::error::{ConfigError, Error};
use crate::prompt::system;
use crate::protocol::{Protocol, Serves, json};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;
use serde::Deserialize;
use std::io::BufReader;
use ureq::Body;
use ureq::http::Response;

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

    fn error(response: Response<Body>) -> Result<crate::response::Response, Error> {
        let status = response.status();
        let body = response.into_body().read_to_string()?;
        let msg = json::parse::<ErrorResponse>(&body).map(|e| e.error.message).unwrap_or(body);
        Err(Error::Protocol(format!("{status}: {msg}")))
    }

    fn call<P: Protocol, M: ModelFor<Self>>(
        &self,
        model: M,
        reasoning: Reasoning,
        messages: Vec<Message>,
    ) -> Result<crate::response::Response, Error>
    where
        Self: Serves<P>,
    {
        let url = Self::url(model.name());
        let key = self.key()?;
        let system = system()?;

        let reasoning = Self::reasoning(reasoning);
        let request = P::request(model.name(), reasoning, system, messages);

        log::debug!("request sent: {} with {}", Self::NAME, model.name());

        if log::log_enabled!(log::Level::Trace) {
            log::trace!("{}", json::to_string(&request)?)
        }

        let mut req = ureq::post(url).config().http_status_as_error(false).build();
        let headers = Self::headers(key);

        if log::log_enabled!(log::Level::Trace) {
            log::trace!("{}", json::to_string(&headers)?);
        }

        for (key, value) in headers {
            req = req.header(key, value);
        }

        let response = req.send_json(request)?;

        let status = response.status();
        if !status.is_success() {
            return Self::error(response);
        }

        log::debug!("response: {}", status);
        log::trace!("{:#?}", response.headers());
        log::trace!("{:#?}", response.body());

        Ok(crate::response::Response::new(StreamBody::new(
            BufReader::new(response.into_body().into_reader()),
            P::extract,
        )))
    }
}

pub trait ModelFor<P: Provider> {
    fn name(&self) -> &'static str;
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: ErrorDetail,
}

#[derive(Deserialize)]
pub struct ErrorDetail {
    pub r#type: String,
    pub message: String,
}
