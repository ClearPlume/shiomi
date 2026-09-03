use crate::error::Error;
use crate::model::Claude;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

pub struct Anthropic;

impl Provider for Anthropic {
    const NAME: &'static str = "Anthropic";
    const KEY_ENV: &'static str = "ANTHROPIC_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://api.anthropic.com/v1/messages";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
    }
}

impl ModelFor<Anthropic> for Claude {
    fn name(&self) -> &'static str {
        match self {
            Claude::Haiku => "claude-haiku-4-5",
            Claude::Sonnet => "claude-sonnet-5",
            Claude::Opus => "claude-opus-5",
            Claude::Fable => "claude-fable-5-1",
        }
    }
}
