use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::ChatGPT;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Clone, Default)]
pub struct OpenAI(pub super::Credentials);

impl Provider for OpenAI {
    const NAME: &'static str = "OpenAI";
    const KEY_ENV: &'static str = "OPEN_AI_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        super::models::bearer("https://api.openai.com/v1/models", self.key()?)
    }
}

impl Serves<ChatCompletions> for OpenAI {
    type Reasoning = ReasoningEffortField;

    fn url(_: &str) -> String {
        "https://api.openai.com/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for OpenAI {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://api.openai.com/v1/responses".to_string()
    }
}

impl ModelFor<OpenAI> for ChatGPT {
    fn name(&self) -> &'static str {
        match self {
            ChatGPT::Mini => "gpt-5.6-luna",
            ChatGPT::Standard => "gpt-5.6-terra",
            ChatGPT::Pro => "gpt-5.6-sol",
        }
    }
}

#[derive(Serialize)]
pub struct ReasoningEffortField {
    reasoning_effort: ReasoningEffort,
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
                Reasoning::Max => ReasoningEffort::XHigh,
                Reasoning::Medium => ReasoningEffort::Medium,
                Reasoning::Low => ReasoningEffort::Low,
                Reasoning::None => ReasoningEffort::None,
            },
        }
    }
}
