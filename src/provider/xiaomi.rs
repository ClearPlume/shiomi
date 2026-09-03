use crate::error::Error;
use crate::model::MiMo;
use crate::prompt::system;
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::StreamBody;

pub struct Xiaomi;

impl Provider for Xiaomi {
    const NAME: &'static str = "Xiaomi";
    const KEY_ENV: &'static str = "XIAOMI_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://api.xiaomimimo.com/v1/chat/completions";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        todo!()
    }
}

impl ModelFor<Xiaomi> for MiMo {
    fn name(&self) -> &'static str {
        match self {
            MiMo::Standard => "mimo-v2.5",
            MiMo::Pro => "mimo-v2.5-pro",
        }
    }
}
