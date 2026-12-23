pub mod request;
mod response;

use crate::error::Error;
use crate::program::launch::Launch;
use crate::protocol::{Chunk, Extracted, Piece, PieceKind, Protocol, StopReason, TextCursor, json};
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone)]
pub struct GenerateContent;

impl Protocol for GenerateContent {
    const NAME: &'static str = "generate_content";
    type Cursor = TextCursor;
    type Request<R: Serialize> = request::Request<R>;

    fn request<'a, R: Serialize>(
        _model: &str,
        reasoning: R,
        briefing: &str,
        tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R> {
        Self::Request {
            system_instruction: request::Content {
                role: None,
                parts: vec![json!({"text":briefing})],
            },
            tools: if tools.is_empty() {
                vec![]
            } else {
                let declarations: Vec<_> = tools
                    .iter()
                    .map(|tool| {
                        let mut schema = tool.parameters.clone();
                        if let Some(object) = schema.as_object_mut() {
                            object.remove("$schema");
                        }
                        json!({"name":tool.name,"description":tool.description,"parametersJsonSchema":schema})
                    })
                    .collect();
                vec![json!({"functionDeclarations":declarations})]
            },
            generation_config: request::GenerationConfig { reasoning },
            contents: request::history(launches),
        }
    }

    fn extract(cursor: &mut TextCursor, line: &str) -> Result<Extracted, Error> {
        let chunk = json::parse::<response::ResponseChunk>(line)?;
        let Some(candidate) = chunk.candidates.into_iter().next() else {
            return Ok(Extracted::Skip);
        };

        let stop = match candidate.finish_reason.as_deref() {
            None => None,
            Some("STOP") => Some(StopReason::Stop),
            Some("MAX_TOKENS") => Some(StopReason::Length),
            Some("SAFETY" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "ESCALATION" | "RECITATION" | "LANGUAGE") => {
                Some(StopReason::ContentFilter)
            }
            Some(other) => return Err(Error::Protocol(format!("unsupported finish reason: {other}"))),
        };
        let mut pieces = vec![];
        for part in candidate.content.parts {
            // A signed part must remain separate even between two text fragments.
            if part.thought_signature.is_some() {
                cursor.separate();
            }
            let index = if let Some(call) = part.function_call {
                if call.partial_args.is_some() || call.will_continue == Some(true) {
                    return Err(Error::Protocol("unexpected partial function arguments".into()));
                }
                cursor.separate();
                let start = cursor.piece(
                    None,
                    PieceKind::ToolCallStart {
                        id: call.id.filter(|s| !s.is_empty()),
                        name: call.name,
                    },
                );
                let index = start.index;
                pieces.push(start);
                pieces.push(Piece {
                    index,
                    kind: PieceKind::ToolCallDelta(serde_json::Value::Object(call.args).to_string()),
                });
                index
            } else {
                let text = match part.text {
                    Some(text) => text,
                    None if part.thought_signature.is_some() => String::new(),
                    None => return Err(Error::Protocol("unsupported Generate Content part".into())),
                };
                let kind = if part.thought.unwrap_or(false) {
                    PieceKind::Reasoning(text)
                } else {
                    PieceKind::Text(text)
                };
                let piece = cursor.piece(None, kind);
                let index = piece.index;
                pieces.push(piece);
                index
            };
            if let Some(signature) = part.thought_signature {
                pieces.push(Piece {
                    index,
                    kind: PieceKind::Echo(signature.into()),
                });
                cursor.separate();
            }
        }
        Ok(Chunk {
            model: chunk.model_version,
            pieces,
        }
        .extracted(stop))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Model,
}

#[cfg(test)]
mod tests {
    #[test]
    fn partial_calls_cannot_be_executed_as_empty_calls() {
        use super::*;
        let line = r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"get_time","partialArgs":[],"willContinue":true}}]},"finishReason":"STOP"}]}"#;
        assert!(GenerateContent::extract(&mut TextCursor::default(), line).is_err());
    }

    mod chunk {
        use crate::protocol::Protocol;
        use crate::protocol::generate_content::GenerateContent;
        use crate::protocol::{Chunk, Extracted, Piece, PieceKind};

        #[test]
        fn thinking() {
            const THINKING: &str = r#"
            {
                "candidates": [
                    {
                        "content": {
                            "parts": [
                                {
                                    "text": "**Initiating Input Analysis**",
                                    "thought": true
                                }
                            ],
                            "role": "model"
                        }
                    }
                ],
                "modelVersion": "gemini-3.5-flash-lite"
            }
            "#;
            let extracted = GenerateContent::extract(&mut Default::default(), THINKING).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gemini-3.5-flash-lite".to_string()),
                    pieces: vec![Piece {
                        index: 0,
                        kind: PieceKind::Reasoning("**Initiating Input Analysis**".to_string())
                    }],
                }),
            );
        }

        #[test]
        fn text() {
            const TEXT: &str = r#"
            {
                "candidates": [
                    {
                        "content": {
                            "parts": [
                                {
                                    "text": "你好！我是由 Google 训练的大型语言模型"
                                },
                                {
                                    "text": "。请问有什么我可以帮你的吗？"
                                },
                                {
                                    "text": ""
                                }
                            ],
                            "role": "model"
                        }
                    }
                ],
                "modelVersion": "gemini-3.5-flash-lite"
            }
            "#;
            let extracted = GenerateContent::extract(&mut Default::default(), TEXT).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gemini-3.5-flash-lite".to_string()),
                    pieces: vec![
                        Piece {
                            index: 0,
                            kind: PieceKind::Text("你好！我是由 Google 训练的大型语言模型".to_string())
                        },
                        Piece {
                            index: 0,
                            kind: PieceKind::Text("。请问有什么我可以帮你的吗？".to_string())
                        },
                        Piece {
                            index: 0,
                            kind: PieceKind::Text(String::new())
                        },
                    ],
                }),
            );
        }
    }

    mod skip {
        use crate::protocol::Extracted;
        use crate::protocol::Protocol;
        use crate::protocol::generate_content::GenerateContent;

        #[test]
        fn skip() {
            const SKIP: &str = r#"{"candidates": [],"modelVersion":"gemini-3.5-flash-lite"}"#;

            let extracted = GenerateContent::extract(&mut Default::default(), SKIP).unwrap();
            assert_eq!(extracted, Extracted::Skip);
        }
    }

    mod end {
        use crate::protocol::Protocol;
        use crate::protocol::generate_content::GenerateContent;
        use crate::protocol::{Extracted, StopReason};

        #[test]
        fn stop() {
            const STOP: &[&str] = &[r#"{"candidates":[{"content":{"parts":[]},"finishReason":"STOP"}],"modelVersion":"gemini-3.5-flash-lite"}"#];

            for &stop in STOP {
                let extracted = GenerateContent::extract(&mut Default::default(), stop).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Stop), "{}", stop);
            }
        }

        #[test]
        fn length() {
            const LENGTH: &[&str] =
                &[r#"{"candidates":[{"content":{"parts":[]},"finishReason":"MAX_TOKENS"}],"modelVersion":"gemini-3.5-flash-lite"}"#];

            for &length in LENGTH {
                let extracted = GenerateContent::extract(&mut Default::default(), length).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Length), "{}", length);
            }
        }

        #[test]
        fn content_filter() {
            const CONTENT_FILTER: &[&str] = &[
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"SAFETY"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"BLOCKLIST"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"PROHIBITED_CONTENT"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"SPII"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"ESCALATION"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"RECITATION"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"LANGUAGE"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
            ];

            for &content_filter in CONTENT_FILTER {
                let extracted = GenerateContent::extract(&mut Default::default(), content_filter).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::ContentFilter), "{}", content_filter);
            }
        }

        #[test]
        fn error() {
            const ERROR: &[&str] = &[
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"OTHER"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"IMAGE_SAFETY"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"UNEXPECTED_TOOL_CALL"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
                r#"{"candidates":[{"content":{"parts":[]},"finishReason":"MISSING_THOUGHT_SIGNATURE"}],"modelVersion":"gemini-3.5-flash-lite"}"#,
            ];

            for &error in ERROR {
                assert!(GenerateContent::extract(&mut Default::default(), error).is_err(), "{}", error);
            }
        }
    }
}
