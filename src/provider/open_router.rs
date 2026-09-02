use crate::error::Error;
use crate::model::{ChatGPT, Claude, DeepSeek, Gemini, Grok, MiMo};
use crate::prompt::system;
use crate::protocol::open_ai::{ChatCompletionChunk, ChatCompletionRequest, ChatMessage, ReasoningConfig};
use crate::provider::{ModelFor, Provider};
use crate::request::{Message, Reasoning};
use crate::stream::{Chunk, StreamBody};
use std::io::BufReader;

pub struct OpenRouter;

impl Provider for OpenRouter {
    const NAME: &'static str = "OpenRouter";
    const KEY_ENV: &'static str = "OPEN_ROUTER_API_KEY";

    fn call<M: ModelFor<Self>>(&self, model: M, reasoning: Reasoning, messages: Vec<Message>) -> Result<StreamBody, Error> {
        let url = "https://openrouter.ai/api/v1/chat/completions";
        let key = self.key()?;
        let model = model.name();
        let system = system()?;

        let mut chat = vec![system];
        chat.extend(messages);

        let request = ChatCompletionRequest::new(
            model,
            ReasoningConfig { effort: reasoning.into() },
            chat.into_iter().map(ChatMessage::from).collect(),
        );

        log::debug!("request sent: {} with {}", Self::NAME, request.model);

        if log::log_enabled!(log::Level::Trace) {
            log::trace!("{}", serde_json::to_string(&request)?)
        }

        let response = ureq::post(url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("Authorization", format!("Bearer {key}"))
            .content_type("application/json")
            .send_json(request)?;

        log::debug!("response: {}", response.status());
        log::trace!("{:#?}", response.headers());
        log::trace!("{:#?}", response.body());

        Ok(StreamBody::new(BufReader::new(response.into_body().into_reader()), |x| {
            let chunk = serde_json::from_str::<ChatCompletionChunk>(x).map_err(Error::Json)?;
            let Some(delta) = chunk.choices.first().map(|choice| &choice.delta) else {
                return Ok(None);
            };
            Ok(Some(Chunk {
                model: chunk.model,
                text: delta.content.to_string(),
                reasoning: delta.reasoning.clone(),
            }))
        }))
    }
}

impl ModelFor<OpenRouter> for Claude {
    fn name(&self) -> &'static str {
        match self {
            Claude::Haiku => "anthropic/claude-haiku-4.5",
            Claude::Sonnet => "anthropic/claude-sonnet-5",
            Claude::Opus => "anthropic/claude-opus-5",
            Claude::Fable => "anthropic/claude-fable-5.1",
        }
    }
}

impl ModelFor<OpenRouter> for ChatGPT {
    fn name(&self) -> &'static str {
        match self {
            ChatGPT::Mini => "openai/gpt-5.6-luna",
            ChatGPT::Standard => "openai/gpt-5.6-terra",
            ChatGPT::Pro => "openai/gpt-5.6-sol",
        }
    }
}

impl ModelFor<OpenRouter> for MiMo {
    fn name(&self) -> &'static str {
        match self {
            MiMo::Standard => "xiaomi/mimo-v2.5",
            MiMo::Pro => "xiaomi/mimo-v2.5-pro",
        }
    }
}

impl ModelFor<OpenRouter> for DeepSeek {
    fn name(&self) -> &'static str {
        match self {
            DeepSeek::Flash => "deepseek/deepseek-v4-flash",
            DeepSeek::Pro => "deepseek/deepseek-v4-pro",
        }
    }
}

impl ModelFor<OpenRouter> for Grok {
    fn name(&self) -> &'static str {
        match self {
            Grok::Standard => "x-ai/grok-4.6",
        }
    }
}

impl ModelFor<OpenRouter> for Gemini {
    fn name(&self) -> &'static str {
        match self {
            Gemini::FlashLite => "google/gemini-3.5-flash-lite",
            Gemini::Flash => "google/gemini-3.8-flash",
            Gemini::Pro => "google/gemini-3.1-pro-preview",
        }
    }
}
