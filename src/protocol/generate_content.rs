pub mod request;
mod response;

use crate::error::Error;
use crate::program::launch::Launch;
use crate::protocol::{ChatMessage, Chunk, Extracted, PieceKind, Protocol, StopReason, TextCursor, json, messages};
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};

pub struct GenerateContent;

impl Protocol for GenerateContent {
    const NAME: &'static str = "generate_content";
    type Cursor = TextCursor;
    type Request<R: Serialize> = request::Request<R>;

    fn request<'a, R: Serialize>(
        _model: &str,
        reasoning: R,
        briefing: &str,
        _tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R> {
        Self::Request {
            system_instruction: ChatMessage {
                role: crate::role::Role::System,
                content: briefing.into(),
            }
            .into(),
            generation_config: request::GenerationConfig { reasoning },
            contents: messages(launches).map(request::Content::from).collect(),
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
        let pieces = candidate
            .content
            .parts
            .into_iter()
            .map(|part| {
                let kind = if part.thought.unwrap_or(false) {
                    PieceKind::Reasoning(part.text)
                } else {
                    PieceKind::Text(part.text)
                };
                cursor.piece(None, kind)
            })
            .collect();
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
