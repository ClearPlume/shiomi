use crate::model::ChatGPT;
use crate::protocol::Serves;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::responses::Responses;
use crate::provider::{ModelFor, Provider};

pub struct OpenAI;

impl Provider for OpenAI {
    const NAME: &'static str = "OpenAI";
    const KEY_ENV: &'static str = "OPEN_AI_API_KEY";
}

impl Serves<ChatCompletions> for OpenAI {
    fn url(_: &str) -> String {
        "https://api.openai.com/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for OpenAI {
    fn url(_: &str) -> String {
        "https://api.openai.com/v1/responses".to_string()
    }
}

impl ModelFor<OpenAI> for ChatGPT {
    fn name(&self) -> &'static str {
        match self {
            ChatGPT::Mini => "gpt-5.6-luna",
            ChatGPT::Standard => "gpt-5.6-terra",
            ChatGPT::Pro => "gpt-5.6-sol",
        }
    }
}
