use crate::error::Error;
use crate::provider::Provider;
use crate::request::{Message, Reasoning};
use crate::stream::Chunk;
use serde::Serialize;

pub mod chat_completions;
pub mod generate_content;
pub mod interaction;
pub mod messages;
pub mod responses;
pub mod json;

pub trait Protocol {
    type Request: Serialize;

    fn request(model: &'static str, reasoning: Reasoning, system: Message, messages: Vec<Message>) -> Self::Request;
    fn extract(line: &str) -> Result<Option<Chunk>, Error>;
}

pub trait Serves<P: Protocol>: Provider {
    fn url(model: &str) -> String;
}
