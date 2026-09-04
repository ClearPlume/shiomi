use crate::error::Error;
use crate::protocol::Protocol;
use crate::request::{Message, Reasoning};
use crate::role::Role;
use crate::stream::Chunk;
use serde::{Deserialize, Serialize};

pub struct ChatCompletions;

impl Protocol for ChatCompletions {
    type Request = Request;

    fn request(model: &'static str, reasoning: Reasoning, messages: Vec<Message>) -> Self::Request {
        Self::Request {
            model,
            reasoning: ReasoningConfig {
                effort: match reasoning {
                    Reasoning::Max => ReasoningEffort::Xhigh,
                    Reasoning::Medium => ReasoningEffort::Medium,
                    Reasoning::Low => ReasoningEffort::Low,
                    Reasoning::None => ReasoningEffort::None,
                },
            },
            messages: messages
                .into_iter()
                .map(|message| ChatMessage {
                    role: message.role,
                    content: message.content,
                })
                .collect(),
            stream: true,
        }
    }

    fn extract(line: &str) -> Result<Option<Chunk>, Error> {
        let chunk = serde_json::from_str::<ResponseChunk>(line)?;
        let Some(delta) = chunk.choices.first().map(|choice| &choice.delta) else {
            return Ok(None);
        };
        Ok(Some(Chunk {
            model: chunk.model,
            text: delta.content.to_string(),
            reasoning: delta.reasoning.clone(),
        }))
    }
}

#[derive(Serialize)]
pub struct Request {
    model: &'static str,
    reasoning: ReasoningConfig,
    messages: Vec<ChatMessage>,
    stream: bool,
}

#[derive(Serialize)]
struct ReasoningConfig {
    effort: ReasoningEffort,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    Xhigh,
    High,
    Medium,
    Low,
    Minimal,
    None,
}

#[derive(Serialize)]
struct ChatMessage {
    role: Role,
    content: String,
}

#[derive(Deserialize)]
struct ResponseChunk {
    choices: Vec<Choice>,
    model: String,
}

#[derive(Deserialize)]
struct Choice {
    delta: Delta,
}

#[derive(Deserialize)]
struct Delta {
    role: Option<Role>,
    content: String,
    reasoning: Option<String>,
}
