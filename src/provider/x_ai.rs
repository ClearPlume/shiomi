use crate::model::Grok;
use crate::protocol::Serves;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::provider::{ModelFor, Provider};

#[allow(non_camel_case_types)]
pub struct xAI;

impl Provider for xAI {
    const NAME: &'static str = "xAI";
    const KEY_ENV: &'static str = "X_AI_API_KEY";
}

impl Serves<ChatCompletions> for xAI {
    fn url(_: &str) -> String {
        "https://api.x.ai/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for xAI {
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
