use crate::error::Error;
use crate::program::content::Content;
use crate::program::launch::Launch;
use crate::provider::Provider;
use crate::request::Reasoning;
use crate::role::Role;
use crate::tool::ToolSpec;
use serde::Serialize;
use serde_json::Value;
use ureq::http::HeaderValue;

pub mod chat_completions;
pub mod generate_content;
pub mod interaction;
pub mod json;
pub mod messages;
pub mod responses;
pub mod stream;

pub trait Protocol {
    const NAME: &'static str;

    type Cursor: Default;
    type Request<R: Serialize>: Serialize;

    fn request<'a, R: Serialize>(
        model: &str,
        reasoning: R,
        briefing: &str,
        tools: &[ToolSpec],
        launches: impl IntoIterator<Item = &'a Launch>,
    ) -> Self::Request<R>;
    fn extract(cursor: &mut Self::Cursor, line: &str) -> Result<Extracted, Error>;
    fn tool_identify(_id: Option<&String>, _name: &String) -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        format!("local_{}", NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

// Providers can declare endpoints before a codec exists. Craft still requires P: Protocol.
pub trait Serves<P>: Provider {
    const MODEL_SWITCH: bool = false;

    type Reasoning: Serialize + From<Reasoning>;

    fn url(model: &str) -> String;
    fn headers(key: String) -> Vec<(&'static str, HeaderValue)> {
        let mut headers = Vec::new();

        let mut auth = HeaderValue::from_bytes(format!("Bearer {key}").as_bytes()).expect(r"¯\_(ツ)_/¯");
        auth.set_sensitive(true);
        headers.push(("Authorization", auth));

        headers
    }
    fn reasoning(reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }
}

#[derive(Debug, PartialEq)]
pub enum Extracted {
    Chunk(Chunk),
    Final(Chunk, StopReason),
    Skip,
    End(StopReason),
}

#[derive(PartialEq, Eq, Debug, Serialize, Clone, Copy)]
pub enum StopReason {
    Stop,
    Length,
    ContentFilter,
}

#[derive(Debug, PartialEq)]
pub struct Chunk {
    pub model: Option<String>,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, PartialEq)]
pub struct Piece {
    pub index: usize,
    pub kind: PieceKind,
}

#[derive(Debug, PartialEq)]
pub enum PieceKind {
    Reasoning(String),
    Text(String),
    ToolCallStart { id: Option<String>, name: String },
    ToolCallDelta(String),
    Echo(Value),
}

#[derive(Serialize)]
pub struct ReasoningPlaceholder;

impl From<Reasoning> for ReasoningPlaceholder {
    fn from(_: Reasoning) -> Self {
        Self
    }
}

// The legacy text protocols send the answer, not the local reasoning summary.
#[derive(Serialize)]
struct ChatMessage {
    role: Role,
    content: String,
}

fn with_context<'a>(launches: impl IntoIterator<Item = &'a Launch>) -> impl Iterator<Item = (&'a Launch, Option<String>)> {
    let mut previous = None;
    launches.into_iter().map(move |launch| {
        let context = launch.environment.context_after(previous);
        previous = Some(launch);
        (launch, context)
    })
}

fn messages<'a>(launches: impl IntoIterator<Item = &'a Launch>) -> impl Iterator<Item = ChatMessage> {
    with_context(launches).flat_map(|(launch, context)| {
        let user = ChatMessage {
            role: Role::User,
            content: launch.directive.clone(),
        };
        let answers = launch.trajectory.iter().filter_map(|burn| {
            let content: String = burn
                .output
                .iter()
                .filter_map(|element| match &element.content {
                    Content::Text(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            (!content.is_empty()).then_some(ChatMessage {
                role: Role::Assistant,
                content,
            })
        });
        context
            .into_iter()
            .map(|content| ChatMessage { role: Role::User, content })
            .chain(std::iter::once(user))
            .chain(answers)
    })
}

// Without a wire index, consecutive fragments of the same kind form one element.
#[derive(Default)]
pub struct TextCursor {
    current: Option<std::mem::Discriminant<PieceKind>>,
    index: usize,
}

impl TextCursor {
    fn piece(&mut self, index: Option<usize>, kind: PieceKind) -> Piece {
        let next = std::mem::discriminant(&kind);
        if let Some(index) = index {
            self.index = index;
        } else if self.current.is_some_and(|prev| prev != next) {
            self.index += 1;
        }
        self.current = Some(next);
        Piece { index: self.index, kind }
    }
}

impl Chunk {
    fn extracted(self, stop: Option<StopReason>) -> Extracted {
        match stop {
            Some(reason) if self.pieces.is_empty() => Extracted::End(reason),
            Some(reason) => Extracted::Final(self, reason),
            None => Extracted::Chunk(self),
        }
    }
}
