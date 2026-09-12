pub mod request;
mod response;

use crate::error::Error;
use crate::protocol::{Protocol, json};
use crate::request::Message;
use crate::stream::{Chunk, Extracted, Piece, StopReason};
use serde::{Deserialize, Serialize};

pub struct GenerateContent;

impl Protocol for GenerateContent {
    type Request<R: Serialize> = request::Request<R>;

    fn request<R: Serialize>(_: &'static str, reasoning: R, system: Message, messages: Vec<Message>) -> Self::Request<R> {
        Self::Request {
            system_instruction: system.into(),
            generation_config: request::GenerationConfig { reasoning },
            contents: messages.into_iter().map(request::Content::from).collect(),
        }
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        let chunk = json::parse::<response::ResponseChunk>(line)?;
        let Some(candidate) = chunk.candidates.into_iter().next() else {
            return Ok(Extracted::Skip);
        };

        if let Some(stop_reason) = candidate.finish_reason {
            return match stop_reason.as_str() {
                "STOP" => Ok(Extracted::End(StopReason::Stop)),
                "MAX_TOKENS" => Ok(Extracted::End(StopReason::Length)),
                "SAFETY" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "ESCALATION" | "RECITATION" | "LANGUAGE" => {
                    Ok(Extracted::End(StopReason::ContentFilter))
                }
                _ => Err(Error::Protocol(format!("unsupported finish reason: {stop_reason}"))),
            };
        }

        let delta = candidate.content;

        Ok(Extracted::Chunk(Chunk {
            model: Some(chunk.model_version),
            role: delta.role.map(|r| match r {
                Role::User => crate::role::Role::User,
                Role::Model => crate::role::Role::Assistant,
            }),
            pieces: delta
                .parts
                .into_iter()
                .map(|part| {
                    let thought = part.thought.unwrap_or(false);
                    if thought { Piece::Reasoning(part.text) } else { Piece::Text(part.text) }
                })
                .collect(),
        }))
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
        use crate::role::Role;
        use crate::stream::{Chunk, Extracted, Piece};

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
            let extracted = GenerateContent::extract(THINKING).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gemini-3.5-flash-lite".to_string()),
                    role: Some(Role::Assistant),
                    pieces: vec![Piece::Reasoning("**Initiating Input Analysis**".to_string())],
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
            let extracted = GenerateContent::extract(TEXT).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gemini-3.5-flash-lite".to_string()),
                    role: Some(Role::Assistant),
                    pieces: vec![
                        Piece::Text("你好！我是由 Google 训练的大型语言模型".to_string()),
                        Piece::Text("。请问有什么我可以帮你的吗？".to_string()),
                        Piece::Text(String::new()),
                    ],
                }),
            );
        }
    }

    mod skip {
        use crate::protocol::Protocol;
        use crate::protocol::generate_content::GenerateContent;
        use crate::stream::Extracted;

        #[test]
        fn skip() {
            const SKIP: &str = r#"{"candidates": [],"modelVersion":"gemini-3.5-flash-lite"}"#;

            let extracted = GenerateContent::extract(SKIP).unwrap();
            assert_eq!(extracted, Extracted::Skip);
        }
    }

    mod end {
        use crate::protocol::Protocol;
        use crate::protocol::generate_content::GenerateContent;
        use crate::stream::{Extracted, StopReason};

        #[test]
        fn stop() {
            const STOP: &[&str] = &[r#"{"candidates":[{"content":{"parts":[]},"finishReason":"STOP"}],"modelVersion":"gemini-3.5-flash-lite"}"#];

            for &stop in STOP {
                let extracted = GenerateContent::extract(stop).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Stop), "{}", stop);
            }
        }

        #[test]
        fn length() {
            const LENGTH: &[&str] =
                &[r#"{"candidates":[{"content":{"parts":[]},"finishReason":"MAX_TOKENS"}],"modelVersion":"gemini-3.5-flash-lite"}"#];

            for &length in LENGTH {
                let extracted = GenerateContent::extract(length).unwrap();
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
                let extracted = GenerateContent::extract(content_filter).unwrap();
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
                assert!(GenerateContent::extract(error).is_err(), "{}", error);
            }
        }
    }
}
