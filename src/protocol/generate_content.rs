pub mod request;
mod response;

use crate::error::Error;
use crate::protocol::{Protocol, json};
use crate::request::Message;
use crate::stream::{Chunk, Extracted};
use serde::{Deserialize, Serialize};

pub struct GenerateContent;

impl Protocol for GenerateContent {
    type Request<R: Serialize> = request::Request<R>;

    fn request<R: Serialize>(_: &'static str, reasoning: R, system: Message, messages: Vec<Message>) -> Self::Request<R> {
        Self::Request {
            system_instruction: system.into(),
            generation_config: request::GenerationConfig { reasoning },
            contents: messages.into_iter().map(request::Content::from).collect(),
        }
    }

    fn extract(line: &str) -> Result<Extracted, Error> {
        let chunk = json::parse::<response::ResponseChunk>(line)?;
        let Some(delta) = chunk.candidates.into_iter().next().map(|candidate| candidate.content) else {
            return Ok(Extracted::Skip);
        };

        let (thoughts, texts): (Vec<_>, Vec<_>) = delta.parts.into_iter().partition(|part| part.thought.unwrap_or(false));

        let thought: String = thoughts.into_iter().map(|part| part.text).collect();
        let text: String = texts.into_iter().map(|part| part.text).collect();

        Ok(Extracted::Chunk(Chunk {
            model: Some(chunk.model_version),
            text: if text.is_empty() { None } else { Some(text) },
            reasoning: if thought.is_empty() { None } else { Some(thought) },
        }))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Model,
}
