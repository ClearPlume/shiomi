use crate::error::Error;
use crate::model::ChatGPT;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

pub struct OpenAI;

impl Provider for OpenAI {
    const NAME: &'static str = "OpenAI";
    const KEY_ENV: &'static str = "OPEN_AI_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://api.openai.com/v1/chat/completions";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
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
