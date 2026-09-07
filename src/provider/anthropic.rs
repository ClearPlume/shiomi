use crate::model::Claude;
use crate::protocol::Serves;
use crate::protocol::messages::Messages;
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

pub struct Anthropic;

impl Provider for Anthropic {
    const NAME: &'static str = "Anthropic";
    const KEY_ENV: &'static str = "ANTHROPIC_API_KEY";
}

impl Serves<Messages> for Anthropic {
    type Reasoning = ThinkingField;

    fn url(_: &str) -> String {
        "https://api.anthropic.com/v1/messages".to_string()
    }
}

impl ModelFor<Anthropic> for Claude {
    fn name(&self) -> &'static str {
        match self {
            Claude::Haiku => "claude-haiku-4-5",
            Claude::Sonnet => "claude-sonnet-5",
            Claude::Opus => "claude-opus-5",
            Claude::Fable => "claude-fable-5-1",
        }
    }
}

#[derive(Serialize)]
pub struct ThinkingField {
    thinking: ThinkingConfig,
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
    XHigh,
    High,
    Medium,
    Low,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Max => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Max,
                }),
            },
            Reasoning::Medium => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::High,
                }),
            },
            Reasoning::Low => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Low,
                }),
            },
            Reasoning::None => Self {
                thinking: ThinkingConfig { r#type: "disabled" },
                output_config: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod messages {
        use crate::protocol::json;
        use crate::provider::anthropic::ThinkingField;
        use crate::request::Reasoning;

        #[test]
        fn reasoning_max() {
            let field: ThinkingField = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"max"}}"#,
            );
        }

        #[test]
        fn reasoning_medium() {
            let field: ThinkingField = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"high"}}"#,
            );
        }

        #[test]
        fn reasoning_low() {
            let field: ThinkingField = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"low"}}"#,
            );
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingField = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }
}
