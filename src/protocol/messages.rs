use crate::error::Error;
use crate::program::content::Content;
use crate::program::launch::Launch;
use crate::protocol::{Chunk, Extracted, PieceKind, Protocol, StopReason, TextCursor, json};
use crate::request::Reasoning;
use crate::tool::Outcome;
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

pub struct Messages;

#[derive(Deserialize)]
pub struct ErrorDetail {
    pub r#type: String,
    pub message: String,
}

#[derive(Default)]
pub struct Cursor {
    text: TextCursor,
    // Use the initial {} only after the block closes without argument fragments.
    empty: HashSet<usize>,
}

fn history<'a>(launches: impl IntoIterator<Item = &'a Launch>) -> Vec<Value> {
    let mut messages = Vec::new();
    for (launch, context) in super::with_context(launches) {
        if let Some(content) = context {
            messages.push(json!({"role":"user","content":content}));
        }
        messages.push(json!({"role":"user","content":launch.directive}));
        for burn in &launch.trajectory {
            let mut blocks = vec![];
            let mut results = vec![];
            for element in &burn.output {
                match &element.content {
                    Content::Text(text) if !text.is_empty() => blocks.push(json!({"type":"text","text":text})),
                    Content::Reasoning(text) if element.echo.is_some() || !burn.results.is_empty() => {
                        let mut block = json!({"type":"thinking","thinking":text});
                        if let Some(signature) = &element.echo {
                            block["signature"] = signature.clone();
                        }
                        blocks.push(block);
                    }
                    Content::ToolCall(call) => {
                        let id = call.id.as_ref().unwrap_or(&call.identity);
                        // Messages requires an object. Preserve malformed fragments in the error feedback.
                        let input = serde_json::from_str::<Value>(&call.arguments).ok().filter(Value::is_object);
                        let malformed = input.is_none();
                        blocks.push(json!({"type":"tool_use","id":id,"name":call.name,"input":input.unwrap_or_else(||json!({}))}));
                        if let Some(result) = burn.results.iter().find(|r| r.identity == call.identity) {
                            let (error, mut content) = match &result.outcome {
                                Outcome::Executed { success, detail, .. } => (!*success, detail.clone()),
                                Outcome::Denied(note) => (true, format!("Denied by user: {}", note.as_deref().unwrap_or_default())),
                                Outcome::Aborted => (true, "Aborted before execution".into()),
                                Outcome::Unresolved => (true, "Tool unavailable".into()),
                                Outcome::InvalidArguments(reason) => (true, format!("Invalid arguments: {reason}")),
                                Outcome::IncompleteArguments => (true, "Truncated arguments; tool was not executed".into()),
                            };
                            if malformed {
                                content.push_str(&format!("\nOriginal arguments: {}", call.arguments));
                            }
                            results.push(json!({"type":"tool_result","tool_use_id":id,"content":content,"is_error":error}));
                        }
                    }
                    _ => {}
                }
            }
            if !blocks.is_empty() {
                let content = if blocks.len() == 1 && blocks[0]["type"] == "text" {
                    blocks[0]["text"].take()
                } else {
                    Value::Array(blocks)
                };
                messages.push(json!({"role":"assistant","content":content}));
            }
            if !results.is_empty() {
                messages.push(json!({"role":"user","content":results}));
            }
        }
    }
    messages
}

impl Protocol for Messages {
    const NAME: &'static str = "messages";
    type Cursor = Cursor;
    type Request<R: Serialize> = Request<R>;

    fn request<'a, R: Serialize>(
        model: &str,
        reasoning: R,
        briefing: &str,
        tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R> {
        Self::Request {
            model: model.into(),
            system: briefing.into(),
            messages: history(launches),
            tools: tools
                .iter()
                .map(|t| json!({"name":t.name,"description":t.description,"input_schema":t.parameters}))
                .collect(),
            max_tokens: 64000,
            reasoning,
            stream: true,
        }
    }

    fn extract(cursor: &mut Cursor, line: &str) -> Result<Extracted, Error> {
        match json::parse::<Event>(line)? {
            // DeepSeek can close a thinking block with only a signature delta.
            Event::ContentBlockStart {
                index,
                content_block: Some(Block::Thinking { thinking }),
            } => Ok(Extracted::Chunk(Chunk {
                model: None,
                pieces: vec![cursor.text.piece(index, PieceKind::Reasoning(thinking))],
            })),
            Event::MessageStart {
                message: MessageStart { model },
            } => Ok(Extracted::Chunk(Chunk {
                model: Some(model),
                pieces: Vec::new(),
            })),

            Event::ContentBlockStart {
                index,
                content_block: Some(Block::ToolUse { id, name, input }),
            } => {
                let index = index.ok_or_else(|| Error::Protocol("missing tool index".into()))?;
                let mut pieces = vec![cursor.text.piece(
                    Some(index),
                    PieceKind::ToolCallStart {
                        id: id.filter(|s| !s.is_empty()),
                        name,
                    },
                )];
                if input.as_object().is_some_and(|o| o.is_empty()) {
                    cursor.empty.insert(index);
                } else if !input.is_null() {
                    pieces.push(cursor.text.piece(Some(index), PieceKind::ToolCallDelta(input.to_string())));
                }
                Ok(Extracted::Chunk(Chunk { model: None, pieces }))
            }
            Event::ContentBlockStop { index: Some(index) } if cursor.empty.remove(&index) => Ok(Extracted::Chunk(Chunk {
                model: None,
                pieces: vec![cursor.text.piece(Some(index), PieceKind::ToolCallDelta("{}".into()))],
            })),
            Event::ContentBlockDelta { index, delta } => {
                let kind = match delta {
                    BlockUpdate::TextDelta { text } => PieceKind::Text(text),
                    BlockUpdate::ThinkingDelta { thinking } => PieceKind::Reasoning(thinking),
                    BlockUpdate::InputJsonDelta { partial_json } => {
                        let index = index.ok_or_else(|| Error::Protocol("missing tool argument index".into()))?;
                        if !partial_json.is_empty() {
                            cursor.empty.remove(&index);
                        }
                        PieceKind::ToolCallDelta(partial_json)
                    }
                    BlockUpdate::SignatureDelta { signature } => PieceKind::Echo(Value::String(signature)),
                    BlockUpdate::Other => return Ok(Extracted::Skip),
                };
                Ok(Extracted::Chunk(Chunk {
                    model: None,
                    pieces: vec![cursor.text.piece(index, kind)],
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
                "end_turn" | "tool_use" => Ok(Extracted::End(StopReason::Stop)),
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
    messages: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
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
    ContentBlockStart {
        index: Option<usize>,
        content_block: Option<Block>,
    },
    ContentBlockStop {
        index: Option<usize>,
    },
    MessageStart {
        message: MessageStart,
    },
    ContentBlockDelta {
        index: Option<usize>,
        delta: BlockUpdate,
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
enum Block {
    Thinking {
        #[serde(default)]
        thinking: String,
    },
    ToolUse {
        id: Option<String>,
        name: String,
        #[serde(default)]
        input: Value,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BlockUpdate {
    InputJsonDelta {
        partial_json: String,
    },
    SignatureDelta {
        signature: String,
    },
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
            const STOP: &[&str] = &[
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
            ];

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
