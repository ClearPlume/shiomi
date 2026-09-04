use crate::error::Error;
use crate::protocol::Protocol;
use crate::request::{Message, Reasoning};
use crate::stream::Chunk;

pub struct GenerateContent;

impl Protocol for GenerateContent {
    type Request = ();

    fn request(model: &'static str, reasoning: Reasoning, messages: Vec<Message>) -> Self::Request {
        todo!()
    }

    fn extract(line: &str) -> Result<Option<Chunk>, Error> {
        todo!()
    }
}
