use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::MiMo;
use crate::protocol::chat_completions::{ChatCompletions, ReasoningField};
use crate::protocol::messages::Messages;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Clone, Default)]
pub struct Xiaomi(pub super::Credentials);

impl Provider for Xiaomi {
    const NAME: &'static str = "Xiaomi";
    const KEY_ENV: &'static str = "XIAOMI_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.xiaomimimo.com/v1/models", self.key()?)
    }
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

#[derive(Serialize)]
pub struct ThinkingField {
    thinking: ThinkingConfig,
}

#[derive(Serialize)]
struct ThinkingConfig {
    r#type: &'static str,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            thinking: if reasoning == Reasoning::None {
                ThinkingConfig { r#type: "disabled" }
            } else {
                ThinkingConfig { r#type: "enabled" }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod messages {
        use crate::protocol::json;
        use crate::provider::xiaomi::ThinkingField;
        use crate::request::Reasoning;

        #[test]
        fn reasoning() {
            let field: ThinkingField = Reasoning::Low.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"enabled"}}"#);
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingField = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }
}
