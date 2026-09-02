use crate::request::{Message, Reasoning};
use crate::role::Role;
use serde::{Deserialize, Serialize};

// TODO 重构方向：协议是提供商的默认
#[derive(Serialize)]
pub struct ChatCompletionRequest {
    pub model: &'static str,
    pub reasoning: ReasoningConfig,
    pub messages: Vec<ChatMessage>,
    stream: bool,
}

impl ChatCompletionRequest {
    pub fn new(model: &'static str, reasoning: ReasoningConfig, messages: Vec<ChatMessage>) -> Self {
        Self {
            model,
            reasoning,
            messages,
            stream: true,
        }
    }
}

#[derive(Serialize)]
pub struct ReasoningConfig {
    pub effort: ReasoningEffort,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Xhigh,
    High,
    Medium,
    Low,
    Minimal,
    None,
}

#[derive(Serialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

#[derive(Deserialize, Debug)]
pub struct ChatCompletionChunk {
    pub choices: Vec<ChunkChoice>,
    pub model: String,
}

#[derive(Deserialize, Debug)]
pub struct ChunkChoice {
    pub delta: Delta,
}

#[derive(Deserialize, Debug)]
pub struct Delta {
    pub role: String,
    pub content: String,
    pub reasoning: Option<String>,
}

impl From<Reasoning> for ReasoningEffort {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Max => ReasoningEffort::Xhigh,
            Reasoning::Medium => ReasoningEffort::Medium,
            Reasoning::Low => ReasoningEffort::Low,
            Reasoning::None => ReasoningEffort::None,
        }
    }
}

impl From<Message> for ChatMessage {
    fn from(message: Message) -> Self {
        Self {
            role: message.role,
            content: message.content,
        }
    }
}
