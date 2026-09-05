use crate::error::Error;
use crate::protocol::Protocol;
use crate::request::{Message, Reasoning};
use crate::stream::Extracted;

pub struct GenerateContent;

impl Protocol for GenerateContent {
    type Request = ();

    fn request(model: &'static str, reasoning: Reasoning, system: Message, messages: Vec<Message>) -> Self::Request {
        todo!()
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        todo!()
    }
}
