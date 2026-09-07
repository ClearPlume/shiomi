use crate::model::DeepSeek;
use crate::protocol::chat_completions::{ChatCompletions, ReasoningField};
use crate::protocol::messages::Messages;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

pub struct DS;

impl Provider for DS {
    const NAME: &'static str = "DeekSeek";
    const KEY_ENV: &'static str = "DEEPSEEK_API_KEY";
}

impl Serves<ChatCompletions> for DS {
    type Reasoning = ReasoningField;

    fn url(_: &str) -> String {
        "https://api.deepseek.com/chat/completions".to_string()
    }
}

impl Serves<Responses> for DS {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://api.deepseek.com/responses".to_string()
    }
}

impl Serves<Messages> for DS {
    type Reasoning = ThinkingField;

    fn url(_: &str) -> String {
        "https://api.deepseek.com/anthropic/messages".to_string()
    }
}

impl ModelFor<DS> for DeepSeek {
    fn name(&self) -> &'static str {
        match self {
            DeepSeek::Flash => "deepseek-v4-flash",
            DeepSeek::Pro => "deepseek-v4-pro",
        }
    }
}

#[derive(Serialize)]
pub struct ThinkingField {
    thinking: ThinkingConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<ReasoningEffort>,
}

#[derive(Serialize)]
struct ThinkingConfig {
    r#type: &'static str,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    Max,
    High,
    Low,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Max => Self {
                thinking: ThinkingConfig { r#type: "enabled" },
                reasoning_effort: Some(ReasoningEffort::Max),
            },
            Reasoning::Medium => Self {
                thinking: ThinkingConfig { r#type: "enabled" },
                reasoning_effort: Some(ReasoningEffort::High),
            },
            Reasoning::Low => Self {
                thinking: ThinkingConfig { r#type: "enabled" },
                reasoning_effort: Some(ReasoningEffort::Low),
            },
            Reasoning::None => Self {
                thinking: ThinkingConfig { r#type: "disabled" },
                reasoning_effort: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod messages {
        use crate::protocol::json;
        use crate::provider::deepseek::ThinkingField;
        use crate::request::Reasoning;

        #[test]
        fn reasoning_max() {
            let field: ThinkingField = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"max"}"#
            );
        }

        #[test]
        fn reasoning_medium() {
            let field: ThinkingField = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"high"}"#
            );
        }

        #[test]
        fn reasoning_low() {
            let field: ThinkingField = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"low"}"#
            );
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingField = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }
}
