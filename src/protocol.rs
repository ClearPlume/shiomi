use crate::error::Error;
use crate::provider::Provider;
use crate::request::{Message, Reasoning};
use crate::stream::Extracted;
use serde::Serialize;

pub mod chat_completions;
pub mod generate_content;
pub mod interaction;
pub mod json;
pub mod messages;
pub mod responses;

pub trait Protocol {
    type Request: Serialize;

    fn request(model: &'static str, reasoning: Reasoning, system: Message, messages: Vec<Message>) -> Self::Request;
    fn extract(line: &str) -> Result<Extracted, Error>;
}

pub trait Serves<P: Protocol>: Provider {
    fn url(model: &str) -> String;
}
