use crate::catalog::{Model, ModelInfo};
use crate::error::Error;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::messages::Messages;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::Provider;
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Clone, Default)]
pub struct DS(pub super::Credentials);

impl Provider for DS {
    const NAME: &'static str = "DeepSeek";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.deepseek.com/models", self.key()?)
    }
}

impl Serves<ChatCompletions> for DS {
    type Reasoning = ThinkingWithEffort;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.deepseek.com/chat/completions".to_string()
    }
}

impl Serves<Responses> for DS {
    type Reasoning = ReasoningPlaceholder;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.deepseek.com/responses".to_string()
    }
}

impl Serves<Messages> for DS {
    type Reasoning = ThinkingWithOutputConfig;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.deepseek.com/anthropic/messages".to_string()
    }
}

#[derive(Default, Serialize)]
pub struct ThinkingWithEffort {
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<ThinkingConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<ReasoningEffort>,
}

#[derive(Default, Serialize)]
pub struct ThinkingWithOutputConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<ThinkingConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<OutputConfig>,
}

#[derive(Serialize)]
struct ThinkingConfig {
    r#type: &'static str,
}

#[derive(Serialize)]
struct OutputConfig {
    effort: ReasoningEffort,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    Max,
    High,
    Low,
}

impl From<Reasoning> for ThinkingWithEffort {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Default => Self::default(),
            Reasoning::Max => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                reasoning_effort: Some(ReasoningEffort::Max),
            },
            Reasoning::Medium => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                reasoning_effort: Some(ReasoningEffort::High),
            },
            Reasoning::Low => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                reasoning_effort: Some(ReasoningEffort::Low),
            },
            Reasoning::None => Self {
                thinking: Some(ThinkingConfig { r#type: "disabled" }),
                reasoning_effort: None,
            },
        }
    }
}

impl From<Reasoning> for ThinkingWithOutputConfig {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Default => Self::default(),
            Reasoning::Max => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Max,
                }),
            },
            Reasoning::Medium => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::High,
                }),
            },
            Reasoning::Low => Self {
                thinking: Some(ThinkingConfig { r#type: "enabled" }),
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Low,
                }),
            },
            Reasoning::None => Self {
                thinking: Some(ThinkingConfig { r#type: "disabled" }),
                output_config: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod chat_completions {
        use crate::protocol::json;
        use crate::provider::deepseek::ThinkingWithEffort;
        use crate::request::Reasoning;

        #[test]
        fn reasoning_max() {
            let field: ThinkingWithEffort = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"max"}"#
            );
        }

        #[test]
        fn reasoning_medium() {
            let field: ThinkingWithEffort = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"high"}"#
            );
        }

        #[test]
        fn reasoning_low() {
            let field: ThinkingWithEffort = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"reasoning_effort":"low"}"#
            );
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingWithEffort = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }

    mod messages {
        use crate::protocol::json;
        use crate::provider::deepseek::ThinkingWithOutputConfig;
        use crate::request::Reasoning;

        #[test]
        fn reasoning_max() {
            let field: ThinkingWithOutputConfig = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"output_config":{"effort":"max"}}"#,
            );
        }

        #[test]
        fn reasoning_medium() {
            let field: ThinkingWithOutputConfig = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"output_config":{"effort":"high"}}"#,
            );
        }

        #[test]
        fn reasoning_low() {
            let field: ThinkingWithOutputConfig = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"enabled"},"output_config":{"effort":"low"}}"#,
            );
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingWithOutputConfig = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }
}
