use crate::error::Error;
use crate::model::Grok;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

#[allow(non_camel_case_types)]
pub struct xAI;

impl Provider for xAI {
    const NAME: &'static str = "xAI";
    const KEY_ENV: &'static str = "X_AI_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://api.x.ai/v1/chat/completions";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
    }
}

impl ModelFor<xAI> for Grok {
    fn name(&self) -> &'static str {
        match self {
            Grok::Standard => "grok-4.6",
        }
    }
}
