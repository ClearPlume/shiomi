use crate::model::{ChatGPT, Claude, DeepSeek, Gemini, Grok, MiMo};
use crate::protocol::chat_completions::{ReasoningField, ChatCompletions};
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};

pub struct OpenRouter;

impl Provider for OpenRouter {
    const NAME: &'static str = "OpenRouter";
    const KEY_ENV: &'static str = "OPEN_ROUTER_API_KEY";
}

impl Serves<ChatCompletions> for OpenRouter {
    type Reasoning = ReasoningField;

    fn url(_: &str) -> String {
        "https://openrouter.ai/api/v1/chat/completions".to_string()
    }
}

impl Serves<Responses> for OpenRouter {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://openrouter.ai/api/v1/responses".to_string()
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
