use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::Grok;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

#[allow(non_camel_case_types)]
#[derive(Clone, Default)]
pub struct xAI(pub super::Credentials);

impl Provider for xAI {
    const NAME: &'static str = "xAI";
    const KEY_ENV: &'static str = "X_AI_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.x.ai/v1/models", self.key()?)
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

#[derive(Serialize)]
pub struct ReasoningField {
    reasoning: ReasoningConfig,
}

#[derive(Serialize)]
pub struct ReasoningConfig {
    effort: ReasoningEffort,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    XHigh,
    High,
    Medium,
    Low,
}

// noinspection DuplicatedCode
impl From<Reasoning> for ReasoningField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            reasoning: ReasoningConfig {
                effort: match reasoning {
                    Reasoning::Max => ReasoningEffort::XHigh,
                    Reasoning::Medium => ReasoningEffort::High,
                    Reasoning::Low => ReasoningEffort::Medium,
                    // xAI 无法禁用推理
                    Reasoning::None => ReasoningEffort::Low,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::protocol::json;
    use crate::provider::x_ai::ReasoningField;
    use crate::request::Reasoning;

    #[test]
    fn max_maps_to_xhigh() {
        let field: ReasoningField = Reasoning::Max.into();
        assert_eq!(json::to_string(&field).unwrap(), r#"{"reasoning":{"effort":"xhigh"}}"#);
    }

    #[test]
    fn medium_maps_to_high() {
        let field: ReasoningField = Reasoning::Medium.into();
        assert_eq!(json::to_string(&field).unwrap(), r#"{"reasoning":{"effort":"high"}}"#);
    }

    #[test]
    fn low_maps_to_medium() {
        let field: ReasoningField = Reasoning::Low.into();
        assert_eq!(json::to_string(&field).unwrap(), r#"{"reasoning":{"effort":"medium"}}"#);
    }

    #[test]
    fn none_maps_to_low() {
        let field: ReasoningField = Reasoning::None.into();
        assert_eq!(json::to_string(&field).unwrap(), r#"{"reasoning":{"effort":"low"}}"#);
    }
}
