use crate::error::Error;
use crate::protocol::Protocol;
use crate::request::Message;
use crate::stream::Extracted;
use serde::Serialize;

pub struct GenerateContent;

impl Protocol for GenerateContent {
    type Request<R: Serialize> = ();

    fn request<R: Serialize>(model: &'static str, reasoning: R, system: Message, messages: Vec<Message>) -> Self::Request<R> {
        todo!()
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        todo!()
    }
}
