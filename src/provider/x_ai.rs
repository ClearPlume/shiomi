use crate::error::Error;
use crate::model::Grok;
use crate::protocol::chat_completions::{ReasoningField, ChatCompletions};
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves, json};
use crate::provider::{ModelFor, Provider};
use crate::stream::StreamBody;
use serde::Deserialize;
use ureq::Body;
use ureq::http::Response;

#[allow(non_camel_case_types)]
pub struct xAI;

impl Provider for xAI {
    const NAME: &'static str = "xAI";
    const KEY_ENV: &'static str = "X_AI_API_KEY";

    fn error(response: Response<Body>) -> Result<StreamBody, Error> {
        let status = response.status();
        let body = response.into_body().read_to_string()?;
        let msg = json::parse::<ErrorResponse>(&body).map(|e| e.error).unwrap_or(body);
        Err(Error::Protocol(format!("{status}: {msg}")))
    }
}

impl Serves<ChatCompletions> for xAI {
    type Reasoning = ReasoningField;

    fn url(_: &str) -> String {
        "https://api.x.ai/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for xAI {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://api.x.ai/v1/responses".to_string()
    }
}

impl ModelFor<xAI> for Grok {
    fn name(&self) -> &'static str {
        match self {
            Grok::Standard => "grok-4.6",
        }
    }
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: String,
}
