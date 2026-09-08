use crate::error::Error;
use crate::protocol::{Protocol, json};
use crate::request::{Message, Reasoning};
use crate::role::Role;
use crate::stream::{Chunk, Extracted, Piece};
use serde::{Deserialize, Serialize};

pub struct ChatCompletions;

impl Protocol for ChatCompletions {
    type Request<R: Serialize> = Request<R>;

    fn request<R: Serialize>(model: &'static str, reasoning: R, system: Message, messages: Vec<Message>) -> Self::Request<R> {
        let mut voyage = vec![system];
        voyage.extend(messages);

        Self::Request {
            model,
            reasoning,
            messages: voyage
                .into_iter()
                .map(|message| ChatMessage {
                    role: message.role,
                    content: message.content,
                })
                .collect(),
            stream: true,
        }
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        if line == "[DONE]" {
            return Ok(Extracted::End);
        }
        let chunk = json::parse::<ResponseChunk>(line)?;
        let Some(delta) = chunk.choices.into_iter().next().map(|choice| choice.delta) else {
            return Ok(Extracted::Skip);
        };

        let mut pieces = Vec::new();

        if let Some(reasoning) = delta.reasoning.filter(|s| !s.is_empty()) {
            pieces.push(Piece::Reasoning(reasoning));
        }

        if let Some(content) = delta.content.filter(|s| !s.is_empty()) {
            pieces.push(Piece::Text(content));
        }

        Ok(Extracted::Chunk(Chunk {
            model: Some(chunk.model),
            pieces,
        }))
    }
}

#[derive(Serialize)]
pub struct Request<R> {
    model: &'static str,
    #[serde(flatten)]
    reasoning: R,
    messages: Vec<ChatMessage>,
    stream: bool,
}

#[derive(Serialize)]
pub struct ReasoningField {
    reasoning: ReasoningConfig,
}

#[derive(Serialize)]
pub struct ReasoningConfig {
    effort: ReasoningEffort,
}

// noinspection DuplicatedCode
impl From<Reasoning> for ReasoningField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            reasoning: ReasoningConfig {
                effort: match reasoning {
                    Reasoning::Max => ReasoningEffort::Xhigh,
                    Reasoning::Medium => ReasoningEffort::Medium,
                    Reasoning::Low => ReasoningEffort::Low,
                    Reasoning::None => ReasoningEffort::None,
                },
            },
        }
    }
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
    content: Option<String>,
    #[serde(alias = "reasoning_content")]
    reasoning: Option<String>,
}
