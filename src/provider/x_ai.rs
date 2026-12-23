use crate::catalog::{Model, ModelInfo};
use crate::error::Error;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::Provider;
use crate::request::Reasoning;
use serde::Serialize;

#[allow(non_camel_case_types)]
#[derive(Clone, Default)]
pub struct xAI(pub super::Credentials);

impl Provider for xAI {
    const NAME: &'static str = "xAI";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.x.ai/v1/models", self.key()?)
    }
}

impl Serves<ChatCompletions> for xAI {
    type Reasoning = ReasoningField;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.x.ai/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for xAI {
    type Reasoning = ReasoningPlaceholder;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.x.ai/v1/responses".to_string()
    }
}

#[derive(Serialize)]
pub struct ReasoningField {
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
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
        let effort = match reasoning {
            Reasoning::Default => return Self { reasoning: None },
            Reasoning::Max => ReasoningEffort::XHigh,
            Reasoning::Medium => ReasoningEffort::High,
            Reasoning::Low => ReasoningEffort::Medium,
            // xAI 无法禁用推理
            Reasoning::None => ReasoningEffort::Low,
        };
        Self {
            reasoning: Some(ReasoningConfig { effort }),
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
