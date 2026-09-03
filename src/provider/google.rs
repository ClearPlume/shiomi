use crate::error::Error;
use crate::model::Gemini;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

pub struct Google;

impl Provider for Google {
    const NAME: &'static str = "Google";
    const KEY_ENV: &'static str = "GOOGLE_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent",
            model.name()
        );
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
    }
}

impl ModelFor<Google> for Gemini {
    fn name(&self) -> &'static str {
        match self {
            Gemini::FlashLite => "gemini-3.5-flash-lite",
            Gemini::Flash => "gemini-3.8-flash",
            Gemini::Pro => "gemini-3.1-pro-preview",
        }
    }
}
