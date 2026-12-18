use crate::error::Error;
use crate::protocol::{Protocol, json};
use crate::request::{Message, Reasoning};
use crate::role::Role;
use crate::stream::{Chunk, Extracted, Piece, StopReason};
use serde::{Deserialize, Serialize};

pub struct ChatCompletions;

impl Protocol for ChatCompletions {
    type Cursor = Cursor;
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
        let chunk = json::parse::<ResponseChunk>(line)?;
        let Some(choice) = chunk.choices.into_iter().next() else {
            return Ok(Extracted::Skip);
        };

        if let Some(stop_reason) = choice.finish_reason {
            return match stop_reason.as_str() {
                "stop" | "end_turn" => Ok(Extracted::End(StopReason::Stop)),
                "length" => Ok(Extracted::End(StopReason::Length)),
                "content_filter" => Ok(Extracted::End(StopReason::ContentFilter)),
                _ => Err(Error::Protocol(format!("unsupported finish reason: {stop_reason}"))),
            };
        }

        let delta = choice.delta;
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

#[derive(Default)]
struct Cursor {
    current: Option<(Kind, usize)>,
    calls: Vec<usize>,
}

enum Kind {
    Text,
    Reasoning,
    Other,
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
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
    #[serde(alias = "reasoning_content")]
    reasoning: Option<String>,
}

#[cfg(test)]
mod tests {
    mod chunk {
        use crate::protocol::Protocol;
        use crate::protocol::chat_completions::ChatCompletions;
        use crate::stream::{Chunk, Extracted, Piece};

        #[test]
        fn thinking() {
            const THINKING: &str = r#"{"model":"gpt-5.6-luna","choices":[{"delta":{"reasoning_content":"我是"}}]}"#;
            let extracted = ChatCompletions::extract(THINKING).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gpt-5.6-luna".to_string()),
                    pieces: vec![Piece::Reasoning("我是".to_string())],
                }),
            );
        }

        #[test]
        fn text() {
            const TEXT: &str = r#"{"model":"gpt-5.6-luna","choices":[{"delta":{"content":"。"}}]}"#;
            let extracted = ChatCompletions::extract(TEXT).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gpt-5.6-luna".to_string()),
                    pieces: vec![Piece::Text("。".to_string()),],
                }),
            );
        }
    }

    mod skip {
        use crate::protocol::Protocol;
        use crate::protocol::chat_completions::ChatCompletions;
        use crate::stream::Extracted;

        #[test]
        fn skip() {
            const SKIP: &str = r#"{"model":"gpt-5.6-luna","choices":[]}"#;

            let extracted = ChatCompletions::extract(SKIP).unwrap();
            assert_eq!(extracted, Extracted::Skip);
        }
    }

    mod end {
        use crate::protocol::Protocol;
        use crate::protocol::chat_completions::ChatCompletions;
        use crate::stream::{Extracted, StopReason};

        #[test]
        fn stop() {
            const STOP: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"stop"}]}"#];

            for &stop in STOP {
                let extracted = ChatCompletions::extract(stop).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Stop), "{}", stop);
            }
        }

        #[test]
        fn length() {
            const LENGTH: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"length"}]}"#];

            for &length in LENGTH {
                let extracted = ChatCompletions::extract(length).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Length), "{}", length);
            }
        }

        #[test]
        fn content_filter() {
            const CONTENT_FILTER: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"content_filter"}]}"#];

            for &content_filter in CONTENT_FILTER {
                let extracted = ChatCompletions::extract(content_filter).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::ContentFilter), "{}", content_filter);
            }
        }

        #[test]
        fn error() {
            const ERROR: &[&str] = &[
                r#"{"model":"deepseek-flash","choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                r#"{"model":"deepseek-flash","choices":[{"delta":{},"finish_reason":"function_call"}]}"#,
                r#"{"model":"deepseek-flash","choices":[{"delta":{},"finish_reason":"repetition_truncation"}]}"#,
                r#"{"model":"deepseek-flash","choices":[{"delta":{},"finish_reason":"insufficient_system_resource"}]}"#,
            ];

            for &error in ERROR {
                assert!(ChatCompletions::extract(error).is_err(), "{}", error);
            }
        }
    }
}
