use crate::error::Error;
use crate::model::Gemini;
use crate::protocol::generate_content::GenerateContent;
use crate::protocol::generate_content::request::ThinkingField;
use crate::protocol::interaction::Interaction;
use crate::protocol::{ReasoningPlaceholder, Serves, json};
use crate::provider::{ModelFor, Provider};
use crate::stream::StreamBody;
use serde::Deserialize;
use std::collections::HashMap;
use ureq::Body;
use ureq::http::Response;

pub struct Google;

impl Provider for Google {
    const NAME: &'static str = "Google";
    const KEY_ENV: &'static str = "GOOGLE_API_KEY";

    fn error(response: Response<Body>) -> Result<StreamBody, Error> {
        let status = response.status();
        let body = response.into_body().read_to_string()?;
        let msg = json::parse::<Vec<ErrorResponse>>(&body)
            .ok()
            .and_then(|v| v.into_iter().next())
            .map(|e| e.error.message)
            .unwrap_or(body);
        Err(Error::Protocol(format!("{status}: {msg}")))
    }
}

impl Serves<GenerateContent> for Google {
    type Reasoning = ThinkingField;

    fn url(model: &str) -> String {
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse")
    }

    fn headers(key: String) -> HashMap<&'static str, String> {
        let mut headers = HashMap::new();
        headers.insert("content-type", "application/json".to_string());
        headers.insert("x-goog-api-key", key);
        headers
    }
}

impl Serves<Interaction> for Google {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://generativelanguage.googleapis.com/v1beta/interactions".to_string()
    }
}

impl ModelFor<Google> for Gemini {
    fn name(&self) -> &'static str {
        match self {
            Gemini::FlashLite => "gemini-3.5-flash-lite",
            Gemini::Flash => "gemini-3.8-flash",
            Gemini::Pro => "gemini-3.1-pro-preview",
        }
    }
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: String,
}
