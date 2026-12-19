use crate::error::Error;
use crate::program::launch::Launch;
use crate::protocol::{ChatMessage, Chunk, Extracted, PieceKind, Protocol, StopReason, TextCursor, json, messages};
use crate::request::Reasoning;
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};

pub struct Messages;

#[derive(Deserialize)]
pub struct ErrorDetail {
    pub r#type: String,
    pub message: String,
}

impl Protocol for Messages {
    const NAME: &'static str = "messages";
    type Cursor = TextCursor;
    type Request<R: Serialize> = Request<R>;

    fn request<'a, R: Serialize>(
        model: &str,
        reasoning: R,
        briefing: &str,
        _tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R> {
        Self::Request {
            model: model.into(),
            system: briefing.into(),
            messages: messages(launches).collect(),
            max_tokens: 64000,
            reasoning,
            stream: true,
        }
    }

    fn extract(cursor: &mut TextCursor, line: &str) -> Result<Extracted, Error> {
        match json::parse::<Event>(line)? {
            Event::MessageStart {
                message: MessageStart { model },
            } => Ok(Extracted::Chunk(Chunk {
                model: Some(model),
                pieces: Vec::new(),
            })),

            Event::ContentBlockDelta { index, delta } => {
                let kind = match delta {
                    Delta::TextDelta { text } => PieceKind::Text(text),
                    Delta::ThinkingDelta { thinking } => PieceKind::Reasoning(thinking),
                    Delta::Other => return Ok(Extracted::Skip),
                };
                Ok(Extracted::Chunk(Chunk {
                    model: None,
                    pieces: vec![cursor.piece(index, kind)],
                }))
            }

            Event::Error {
                error: ErrorDetail { r#type, message },
            } => Err(Error::Protocol(format!("{}: {}", r#type, message))),

            Event::MessageDelta {
                delta: StopDelta {
                    stop_reason: Some(stop_reason),
                },
            } => match stop_reason.as_str() {
                "end_turn" => Ok(Extracted::End(StopReason::Stop)),
                "max_tokens" | "model_context_window_exceeded" => Ok(Extracted::End(StopReason::Length)),
                "refusal" | "content_filter" => Ok(Extracted::End(StopReason::ContentFilter)),
                _ => Err(Error::Protocol(format!("unsupported finish reason: {stop_reason}"))),
            },

            _ => Ok(Extracted::Skip),
        }
    }
}

#[derive(Serialize)]
pub struct Request<R> {
    model: String,
    system: String,
    messages: Vec<ChatMessage>,
    max_tokens: i32,
    #[serde(flatten)]
    reasoning: R,
    stream: bool,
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
        index: Option<usize>,
        delta: Delta,
    },
    Error {
        error: ErrorDetail,
    },
    MessageDelta {
        delta: StopDelta,
    },
    MessageStop,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct MessageStart {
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

#[derive(Deserialize)]
struct StopDelta {
    stop_reason: Option<String>,
}

#[derive(Serialize)]
pub struct ThinkingField {
    thinking: ThinkingConfig,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        Self {
            thinking: match reasoning {
                Reasoning::Max => ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: Some(32000),
                },
                Reasoning::Medium => ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: Some(8000),
                },
                Reasoning::Low => ThinkingConfig {
                    r#type: "enabled",
                    budget_tokens: Some(2000),
                },
                Reasoning::None => ThinkingConfig {
                    r#type: "disabled",
                    budget_tokens: None,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod chunk {
        use crate::protocol::Protocol;
        use crate::protocol::messages::Messages;
        use crate::protocol::{Chunk, Extracted, Piece, PieceKind};

        #[test]
        fn model() {
            const MESSAGE_START: &str = r#"
            {
                "type": "message_start",
                "message": {
                    "role": "assistant",
                    "model": "deepseek-v4-flash",
                    "content": []
                }
            }
            "#;
            let extracted = Messages::extract(&mut Default::default(), MESSAGE_START).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("deepseek-v4-flash".to_string()),
                    pieces: vec![],
                }),
            );
        }

        #[test]
        fn thinking() {
            const CONTENT_BLOCK_DELTA: &str = r#"
            {
                "type": "content_block_delta",
                "delta": {
                    "type": "thinking_delta",
                    "thinking": "Okay, the user"
                }
            }
            "#;
            let extracted = Messages::extract(&mut Default::default(), CONTENT_BLOCK_DELTA).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: None,
                    pieces: vec![Piece {
                        index: 0,
                        kind: PieceKind::Reasoning("Okay, the user".to_string())
                    }],
                }),
            );
        }

        #[test]
        fn empty_text() {
            const CONTENT_BLOCK_DELTA: &str = r#"
            {
                "type": "content_block_delta",
                "delta": {
                    "type": "text_delta",
                    "text": ""
                }
            }
            "#;
            let extracted = Messages::extract(&mut Default::default(), CONTENT_BLOCK_DELTA).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: None,
                    pieces: vec![Piece {
                        index: 0,
                        kind: PieceKind::Text(String::new())
                    }],
                }),
            );
        }
    }

    mod skip {
        use crate::protocol::Extracted;
        use crate::protocol::Protocol;
        use crate::protocol::messages::Messages;

        #[test]
        fn skip() {
            const SKIP: &[&str] = &[
                r#"{"type": "content_block_start"}"#,
                r#"{"type": "content_block_stop"}"#,
                r#"{"type": "message_stop"}"#,
            ];

            for &skip in SKIP {
                let extracted = Messages::extract(&mut Default::default(), skip).unwrap();
                assert_eq!(extracted, Extracted::Skip, "{}", skip);
            }
        }
    }

    mod end {
        use crate::protocol::Protocol;
        use crate::protocol::messages::Messages;
        use crate::protocol::{Extracted, StopReason};

        #[test]
        fn stop() {
            const STOP: &[&str] = &[r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#];

            for &stop in STOP {
                let extracted = Messages::extract(&mut Default::default(), stop).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Stop), "{}", stop);
            }
        }

        #[test]
        fn length() {
            const LENGTH: &[&str] = &[
                r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"model_context_window_exceeded"}}"#,
            ];

            for &length in LENGTH {
                let extracted = Messages::extract(&mut Default::default(), length).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Length), "{}", length);
            }
        }

        #[test]
        fn content_filter() {
            const CONTENT_FILTER: &[&str] = &[
                r#"{"type":"message_delta","delta":{"stop_reason":"refusal"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"content_filter"}}"#,
            ];

            for &content_filter in CONTENT_FILTER {
                let extracted = Messages::extract(&mut Default::default(), content_filter).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::ContentFilter), "{}", content_filter);
            }
        }

        #[test]
        fn error() {
            const ERROR: &[&str] = &[
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"pause_turn"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"repetition_truncation"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"insufficient_system_resource"}}"#,
            ];

            for &error in ERROR {
                assert!(Messages::extract(&mut Default::default(), error).is_err(), "{}", error);
            }
        }
    }
}
