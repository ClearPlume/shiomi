use crate::model::DeepSeek;
use crate::protocol::Serves;
use crate::protocol::chat_completions::ChatCompletions;
use crate::protocol::messages::Messages;
use crate::protocol::responses::Responses;
use crate::provider::{ModelFor, Provider};

pub struct DS;

impl Provider for DS {
    const NAME: &'static str = "DeekSeek";
    const KEY_ENV: &'static str = "DEEPSEEK_API_KEY";
}

impl Serves<ChatCompletions> for DS {
    fn url(_: &str) -> String {
        "https://api.deepseek.com/chat/completions".to_string()
    }
}

impl Serves<Responses> for DS {
    fn url(_: &str) -> String {
        "https://api.deepseek.com/responses".to_string()
    }
}

impl Serves<Messages> for DS {
    fn url(_: &str) -> String {
        "https://api.deepseek.com/anthropic/messages".to_string()
    }
}

impl ModelFor<DS> for DeepSeek {
    fn name(&self) -> &'static str {
        match self {
            DeepSeek::Flash => "deepseek-v4-flash",
            DeepSeek::Pro => "deepseek-v4-pro",
        }
    }
}
