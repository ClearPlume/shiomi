use crate::error::Error;
use crate::model::DeepSeek;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

pub struct DS;

impl Provider for DS {
    const NAME: &'static str = "DeekSeek";
    const KEY_ENV: &'static str = "DEEPSEEK_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://api.deepseek.com/chat/completions";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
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
