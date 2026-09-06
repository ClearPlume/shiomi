use crate::model::MiMo;
use crate::protocol::chat_completions::{ReasoningField, ChatCompletions};
use crate::protocol::messages::{Messages, ThinkingField};
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};

pub struct Xiaomi;

impl Provider for Xiaomi {
    const NAME: &'static str = "Xiaomi";
    const KEY_ENV: &'static str = "XIAOMI_API_KEY";
}

impl Serves<ChatCompletions> for Xiaomi {
    type Reasoning = ReasoningField;

    fn url(_: &str) -> String {
        "https://api.xiaomimimo.com/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for Xiaomi {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://api.xiaomimimo.com/v1/responses".to_string()
    }
}

impl Serves<Messages> for Xiaomi {
    type Reasoning = ThinkingField;

    fn url(_: &str) -> String {
        "https://api.xiaomimimo.com/anthropic/v1/messages".to_string()
    }
}

impl ModelFor<Xiaomi> for MiMo {
    fn name(&self) -> &'static str {
        match self {
            MiMo::Standard => "mimo-v2.5",
            MiMo::Pro => "mimo-v2.5-pro",
        }
    }
}
