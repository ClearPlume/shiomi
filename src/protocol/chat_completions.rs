use crate::error::Error;
use crate::program::content::Content;
use crate::program::launch::Launch;
use crate::protocol::{Chunk, Extracted, Piece, PieceKind, Protocol, StopReason, TextCursor, json};
use crate::request::Reasoning;
use crate::tool::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone)]
pub struct ChatCompletions;

#[derive(Default)]
pub struct Cursor {
    text: TextCursor,
    reasoning_content: bool,
    // Wire indices number calls only. Local indices include text and reasoning.
    calls: HashMap<usize, usize>,
}

fn history<'a>(briefing: &str, has_tools: bool, launches: impl IntoIterator<Item = &'a Launch>) -> Vec<Value> {
    let mut messages = vec![json!({"role":"system","content":briefing})];
    for (launch, context) in super::with_context(launches) {
        for content in context.iter().chain([&launch.directive]) {
            messages.push(json!({"role":"user","content":content}));
        }
        for burn in &launch.trajectory {
            let mut text = String::new();
            let mut reasoning = String::new();
            let mut calls = vec![];
            let mut results = vec![];
            for element in &burn.output {
                match &element.content {
                    Content::Text(t) => text.push_str(t),
                    Content::Reasoning(t) => {
                        if element.echo.as_ref().and_then(Value::as_str) == Some("reasoning_content") {
                            reasoning.push_str(t);
                        }
                    }
                    Content::ToolCall(call) => {
                        let id = call.id.as_ref().unwrap_or(&call.identity);
                        calls.push(json!({"type":"function","id":id,"function":{"name":call.name,"arguments":call.arguments}}));
                        if let Some(result) = burn.results.iter().find(|r| r.identity == call.identity) {
                            let (error, detail) = super::feedback(&result.outcome);
                            let content = if error { format!("Error: {detail}") } else { detail };
                            results.push(json!({"role":"tool","tool_call_id":id,"content":content}));
                        }
                    }
                }
            }
            if text.is_empty() && calls.is_empty() {
                continue;
            }
            let mut message = json!({"role":"assistant","content":text});
            if !calls.is_empty() {
                message["tool_calls"] = Value::Array(calls);
            }
            if has_tools && !reasoning.is_empty() {
                message["reasoning_content"] = reasoning.into();
            }
            messages.push(message);
            messages.extend(results);
        }
    }
    messages
}

impl Protocol for ChatCompletions {
    const NAME: &'static str = "chat_completions";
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
            reasoning,
            messages: history(briefing, !tools.is_empty(), launches),
            tools: tools
                .iter()
                .map(|t| json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.parameters}}))
                .collect(),
            stream: true,
        }
    }

    fn extract(cursor: &mut Cursor, line: &str) -> Result<Extracted, Error> {
        let chunk = json::parse::<ResponseChunk>(line)?;
        let Some(choice) = chunk.choices.into_iter().next() else {
            return Ok(Extracted::Skip);
        };

        let stop = match choice.finish_reason.as_deref() {
            None => None,
            Some("stop" | "end_turn" | "tool_calls") => Some(StopReason::Stop),
            Some("length") => Some(StopReason::Length),
            Some("content_filter") => Some(StopReason::ContentFilter),
            Some(other) => return Err(Error::Protocol(format!("unsupported finish reason: {other}"))),
        };
        let mut pieces = Vec::new();
        // DeepSeek expects reasoning_content on prior turns when tools are enabled.
        // A provider's reasoning summary is display-only and must not be relabelled.
        for (text, replay) in [(choice.delta.reasoning_content, true), (choice.delta.reasoning, false)] {
            if let Some(text) = text.filter(|s| !s.is_empty()) {
                if cursor.reasoning_content != replay {
                    cursor.text.separate();
                }
                let piece = cursor.text.piece(None, PieceKind::Reasoning(text));
                let index = piece.index;
                pieces.push(piece);
                if replay && !cursor.reasoning_content {
                    pieces.push(Piece {
                        index,
                        kind: PieceKind::Echo(json!("reasoning_content")),
                    });
                }
                cursor.reasoning_content = replay;
            }
        }
        if let Some(content) = choice.delta.content.filter(|s| !s.is_empty()) {
            cursor.reasoning_content = false;
            pieces.push(cursor.text.piece(None, PieceKind::Text(content)));
        }
        for delta in choice.delta.tool_calls.unwrap_or_default() {
            let index = if let Some(&index) = cursor.calls.get(&delta.index) {
                if delta.function.name.is_some_and(|n| !n.is_empty()) || delta.id.is_some_and(|id| !id.is_empty()) {
                    return Err(Error::Protocol("duplicate tool call start".into()));
                }
                index
            } else {
                let name = delta
                    .function
                    .name
                    .filter(|n| !n.is_empty())
                    .ok_or_else(|| Error::Protocol("tool call missing name".into()))?;
                cursor.reasoning_content = false;
                cursor.text.separate();
                let start = cursor.text.piece(
                    None,
                    PieceKind::ToolCallStart {
                        id: delta.id.filter(|s| !s.is_empty()),
                        name,
                    },
                );
                let index = start.index;
                cursor.calls.insert(delta.index, index);
                pieces.push(start);
                index
            };
            if let Some(arguments) = delta.function.arguments.filter(|s| !s.is_empty()) {
                pieces.push(Piece {
                    index,
                    kind: PieceKind::ToolCallDelta(arguments),
                });
            }
        }
        if choice.finish_reason.as_deref() == Some("tool_calls") && cursor.calls.is_empty() {
            return Err(Error::Protocol("tool_calls finish without calls".into()));
        }
        Ok(Chunk { model: chunk.model, pieces }.extracted(stop))
    }
}

#[derive(Serialize)]
pub struct Request<R> {
    model: String,
    #[serde(flatten)]
    reasoning: R,
    messages: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    stream: bool,
}

#[derive(Serialize)]
pub struct ReasoningField {
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
}

#[derive(Serialize)]
pub struct ReasoningConfig {
    effort: ReasoningEffort,
}

// noinspection DuplicatedCode
impl From<Reasoning> for ReasoningField {
    fn from(reasoning: Reasoning) -> Self {
        let effort = match reasoning {
            Reasoning::Default => return Self { reasoning: None },
            Reasoning::Max => ReasoningEffort::Xhigh,
            Reasoning::Medium => ReasoningEffort::Medium,
            Reasoning::Low => ReasoningEffort::Low,
            Reasoning::None => ReasoningEffort::None,
        };
        Self {
            reasoning: Some(ReasoningConfig { effort }),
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
    tool_calls: Option<Vec<CallDelta>>,
    content: Option<String>,
    reasoning_content: Option<String>,
    reasoning: Option<String>,
}

#[derive(Deserialize)]
struct CallDelta {
    index: usize,
    id: Option<String>,
    function: FunctionDelta,
}

#[derive(Deserialize)]
struct FunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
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
                    pieces: vec![
                        Piece {
                            index: 0,
                            kind: PieceKind::Reasoning("我是".to_string())
                        },
                        Piece {
                            index: 0,
                            kind: PieceKind::Echo(serde_json::json!("reasoning_content"))
                        }
                    ],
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
