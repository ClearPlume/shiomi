use crate::error::Error;
use crate::program::launch::Launch;
use crate::provider::Provider;
use crate::request::Reasoning;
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
    fn tool_identify(id: Option<&String>, name: &String) -> String;
}

pub trait Serves<P: Protocol>: Provider {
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

pub enum Extracted {
    Chunk(Chunk),
    Skip,
    End(StopReason),
}

#[derive(PartialEq, Eq, Debug, Serialize, Clone, Copy)]
pub enum StopReason {
    Stop,
    Length,
    ContentFilter,
}

pub struct Chunk {
    pub model: Option<String>,
    pub pieces: Vec<Piece>,
}

pub struct Piece {
    pub index: usize,
    pub kind: PieceKind,
}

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
