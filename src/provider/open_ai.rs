use crate::catalog::{Model, ModelInfo};
use crate::error::Error;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::Provider;
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Clone, Default)]
pub struct OpenAI(pub super::Credentials);

impl Provider for OpenAI {
    const NAME: &'static str = "OpenAI";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.openai.com/v1/models", self.key()?)
    }
}

impl Serves<ChatCompletions> for OpenAI {
    type Reasoning = ReasoningEffortField;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.openai.com/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for OpenAI {
    type Reasoning = ReasoningPlaceholder;

    fn reasoning(_: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }

    fn url(&self, _: &str) -> String {
        "https://api.openai.com/v1/responses".to_string()
    }
}

#[derive(Serialize)]
pub struct ReasoningEffortField {
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<ReasoningEffort>,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    XHigh,
    High,
    Medium,
    Low,
    None,
}

impl From<Reasoning> for ReasoningEffortField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            reasoning_effort: match reasoning {
                Reasoning::Default => None,
                Reasoning::Max => Some(ReasoningEffort::XHigh),
                Reasoning::Medium => Some(ReasoningEffort::Medium),
                Reasoning::Low => Some(ReasoningEffort::Low),
                Reasoning::None => Some(ReasoningEffort::None),
            },
        }
    }
}
