use crate::error::Error;
use crate::program::launch::Launch;
use crate::provider::Provider;
use crate::request::Reasoning;
use crate::tool::Outcome;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolId {
    Messages,
    ChatCompletions,
    GenerateContent,
    Responses,
    Interactions,
}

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

    type Reasoning: Serialize;

    fn url(&self, model: &str) -> String;
    fn headers(&self) -> Result<Vec<(&'static str, HeaderValue)>, Error> {
        Ok(vec![("Authorization", crate::provider::sensitive(&format!("Bearer {}", self.key()?))?)])
    }
    fn reasoning(model: &crate::catalog::Model<Self>, reasoning: Reasoning) -> Self::Reasoning;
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

fn feedback(outcome: &Outcome) -> (bool, String) {
    match outcome {
        Outcome::Executed { success, detail, .. } => (!*success, detail.clone()),
        Outcome::Denied(note) => (true, format!("Denied by user: {}", note.as_deref().unwrap_or_default())),
        Outcome::Aborted => (true, "Aborted before execution".into()),
        Outcome::Unresolved => (true, "Tool unavailable".into()),
        Outcome::InvalidArguments(reason) => (true, format!("Invalid arguments: {reason}")),
        Outcome::IncompleteArguments => (true, "Truncated arguments; tool was not executed".into()),
    }
}

fn with_context<'a>(launches: impl IntoIterator<Item = &'a Launch>) -> impl Iterator<Item = (&'a Launch, Option<String>)> {
    let mut previous = None;
    launches.into_iter().map(move |launch| {
        let context = launch.environment.context_after(previous);
        previous = Some(launch);
        (launch, context)
    })
}

// Without a wire index, consecutive fragments of the same kind form one element.
#[derive(Default)]
pub struct TextCursor {
    current: Option<std::mem::Discriminant<PieceKind>>,
    index: usize,
}

impl TextCursor {
    fn separate(&mut self) {
        if self.current.take().is_some() {
            self.index += 1;
        }
    }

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
