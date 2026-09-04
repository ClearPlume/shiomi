use crate::error::Error;
use crate::protocol::Protocol;
use crate::request::{Message, Reasoning};
use crate::stream::Chunk;

pub struct Messages;

impl Protocol for Messages {
    type Request = ();

    fn request(model: &'static str, reasoning: Reasoning, system: Message, messages: Vec<Message>) -> Self::Request {
        todo!()
    }

    fn extract(line: &str) -> Result<Option<Chunk>, Error> {
        todo!()
    }
}
