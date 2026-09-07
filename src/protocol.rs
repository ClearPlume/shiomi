use crate::error::Error;
use crate::provider::Provider;
use crate::request::{Message, Reasoning};
use crate::stream::Extracted;
use serde::Serialize;
use std::collections::HashMap;

pub mod chat_completions;
pub mod generate_content;
pub mod interaction;
pub mod json;
pub mod messages;
pub mod responses;

pub trait Protocol {
    type Request<R: Serialize>: Serialize;

    fn request<R: Serialize>(model: &'static str, reasoning: R, system: Message, messages: Vec<Message>) -> Self::Request<R>;
    fn extract(line: &str) -> Result<Extracted, Error>;
}

pub trait Serves<P: Protocol>: Provider {
    type Reasoning: Serialize + From<Reasoning>;

    fn url(model: &str) -> String;

    fn headers(key: String) -> HashMap<&'static str, String> {
        let mut headers = HashMap::new();
        headers.insert("content-type", "application/json".to_string());
        headers.insert("Authorization", format!("Bearer {key}"));
        headers
    }

    fn reasoning(reasoning: Reasoning) -> Self::Reasoning {
        reasoning.into()
    }
}

#[derive(Serialize)]
pub struct ReasoningPlaceholder;

impl From<Reasoning> for ReasoningPlaceholder {
    fn from(_: Reasoning) -> Self {
        Self
    }
}
