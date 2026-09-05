use crate::error::Error;
use crate::protocol::{Protocol, json};
use crate::provider::ErrorDetail;
use crate::request::{Message, Reasoning};
use crate::role::Role;
use crate::stream::{Chunk, Extracted};
use serde::{Deserialize, Serialize};

pub struct Messages;

impl Protocol for Messages {
    type Request = Request;

    fn request(model: &'static str, reasoning: Reasoning, system: Message, messages: Vec<Message>) -> Self::Request {
        Self::Request {
            model,
            system: system.content,
            messages: messages
                .into_iter()
                .map(|message| ChatMessage {
                    role: message.role,
                    content: message.content,
                })
                .collect(),
            max_tokens: 64000,
            thinking: match reasoning {
                Reasoning::Max => Some(ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: 32000,
                }),
                Reasoning::Medium => Some(ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: 8000,
                }),
                Reasoning::Low => Some(ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: 2000,
                }),
                Reasoning::None => None,
            },
            stream: true,
        }
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        match json::parse::<Event>(line)? {
            Event::MessageStart {
                message: MessageStart { model, .. },
            } => Ok(Extracted::Chunk(Chunk {
                model: Some(model),
                text: None,
                reasoning: None,
            })),

            Event::ContentBlockDelta {
                delta: Delta::TextDelta { text, .. },
            } => Ok(Extracted::Chunk(Chunk {
                model: None,
                text: Some(text),
                reasoning: None,
            })),

            Event::ContentBlockDelta {
                delta: Delta::ThinkingDelta { thinking, .. },
            } => Ok(Extracted::Chunk(Chunk {
                model: None,
                text: None,
                reasoning: Some(thinking),
            })),

            Event::Error {
                error: ErrorDetail { r#type, message },
            } => Err(Error::Protocol(format!("{}: {}", r#type, message))),

            Event::MessageStop => Ok(Extracted::End),

            _ => Ok(Extracted::Skip),
        }
    }
}

#[derive(Serialize)]
pub struct Request {
    model: &'static str,
    system: String,
    messages: Vec<ChatMessage>,
    max_tokens: i32,
    thinking: Option<ThinkingConfig>,
    stream: bool,
}

#[derive(Serialize)]
struct ChatMessage {
    role: Role,
    content: String,
}

#[derive(Serialize)]
struct ThinkingConfig {
    r#type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget_tokens: Option<i32>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    MessageStart {
        message: MessageStart,
    },
    ContentBlockDelta {
        delta: Delta,
    },
    Error {
        error: ErrorDetail,
    },
    MessageStop,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct MessageStart {
    role: Role,
    model: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    TextDelta {
        text: String,
    },
    ThinkingDelta {
        thinking: String,
    },
    #[serde(other)]
    Other,
}
