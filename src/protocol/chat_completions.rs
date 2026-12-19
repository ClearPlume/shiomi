use crate::error::Error;
use crate::program::launch::Launch;
use crate::protocol::{ChatMessage, Chunk, Extracted, PieceKind, Protocol, StopReason, TextCursor, json, messages};
use crate::request::Reasoning;
use crate::role::Role;
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};

pub struct ChatCompletions;

impl Protocol for ChatCompletions {
    const NAME: &'static str = "chat_completions";
    type Cursor = TextCursor;
    type Request<R: Serialize> = Request<R>;

    fn request<'a, R: Serialize>(
        model: &str,
        reasoning: R,
        briefing: &str,
        _tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R> {
        let system = ChatMessage {
            role: Role::System,
            content: briefing.into(),
        };
        Self::Request {
            model: model.into(),
            reasoning,
            messages: std::iter::once(system).chain(messages(launches)).collect(),
            stream: true,
        }
    }

    fn extract(cursor: &mut TextCursor, line: &str) -> Result<Extracted, Error> {
        let chunk = json::parse::<ResponseChunk>(line)?;
        let Some(choice) = chunk.choices.into_iter().next() else {
            return Ok(Extracted::Skip);
        };

        let stop = match choice.finish_reason.as_deref() {
            None => None,
            Some("stop" | "end_turn") => Some(StopReason::Stop),
            Some("length") => Some(StopReason::Length),
            Some("content_filter") => Some(StopReason::ContentFilter),
            Some(other) => return Err(Error::Protocol(format!("unsupported finish reason: {other}"))),
        };
        let mut pieces = Vec::new();
        if let Some(reasoning) = choice.delta.reasoning.filter(|s| !s.is_empty()) {
            pieces.push(cursor.piece(None, PieceKind::Reasoning(reasoning)));
        }
        if let Some(content) = choice.delta.content.filter(|s| !s.is_empty()) {
            pieces.push(cursor.piece(None, PieceKind::Text(content)));
        }
        Ok(Chunk { model: chunk.model, pieces }.extracted(stop))
    }
}

#[derive(Serialize)]
pub struct Request<R> {
    model: String,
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

#[derive(Deserialize)]
struct ResponseChunk {
    choices: Vec<Choice>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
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
        use crate::protocol::{Chunk, Extracted, Piece, PieceKind};

        #[test]
        fn thinking() {
            const THINKING: &str = r#"{"model":"gpt-5.6-luna","choices":[{"delta":{"reasoning_content":"我是"}}]}"#;
            let extracted = ChatCompletions::extract(&mut Default::default(), THINKING).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gpt-5.6-luna".to_string()),
                    pieces: vec![Piece {
                        index: 0,
                        kind: PieceKind::Reasoning("我是".to_string())
                    }],
                }),
            );
        }

        #[test]
        fn text() {
            const TEXT: &str = r#"{"model":"gpt-5.6-luna","choices":[{"delta":{"content":"。"}}]}"#;
            let extracted = ChatCompletions::extract(&mut Default::default(), TEXT).unwrap();
            assert_eq!(
                extracted,
                Extracted::Chunk(Chunk {
                    model: Some("gpt-5.6-luna".to_string()),
                    pieces: vec![Piece {
                        index: 0,
                        kind: PieceKind::Text("。".to_string())
                    },],
                }),
            );
        }
    }

    mod skip {
        use crate::protocol::Extracted;
        use crate::protocol::Protocol;
        use crate::protocol::chat_completions::ChatCompletions;

        #[test]
        fn skip() {
            const SKIP: &str = r#"{"model":"gpt-5.6-luna","choices":[]}"#;

            let extracted = ChatCompletions::extract(&mut Default::default(), SKIP).unwrap();
            assert_eq!(extracted, Extracted::Skip);
        }
    }

    mod end {
        use crate::protocol::Protocol;
        use crate::protocol::chat_completions::ChatCompletions;
        use crate::protocol::{Extracted, StopReason};

        #[test]
        fn stop() {
            const STOP: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"stop"}]}"#];

            for &stop in STOP {
                let extracted = ChatCompletions::extract(&mut Default::default(), stop).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Stop), "{}", stop);
            }
        }

        #[test]
        fn length() {
            const LENGTH: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"length"}]}"#];

            for &length in LENGTH {
                let extracted = ChatCompletions::extract(&mut Default::default(), length).unwrap();
                assert_eq!(extracted, Extracted::End(StopReason::Length), "{}", length);
            }
        }

        #[test]
        fn content_filter() {
            const CONTENT_FILTER: &[&str] = &[r#"{"model":"gpt-5.6-luna","choices":[{"delta":{},"finish_reason":"content_filter"}]}"#];

            for &content_filter in CONTENT_FILTER {
                let extracted = ChatCompletions::extract(&mut Default::default(), content_filter).unwrap();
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
                assert!(ChatCompletions::extract(&mut Default::default(), error).is_err(), "{}", error);
            }
        }
    }
}
