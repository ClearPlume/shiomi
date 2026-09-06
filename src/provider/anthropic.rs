use crate::model::Claude;
use crate::protocol::Serves;
use crate::protocol::messages::{Messages, ThinkingField};
use crate::provider::{ModelFor, Provider};

pub struct Anthropic;

impl Provider for Anthropic {
    const NAME: &'static str = "Anthropic";
    const KEY_ENV: &'static str = "ANTHROPIC_API_KEY";
}

impl Serves<Messages> for Anthropic {
    type Reasoning = ThinkingField;

    fn url(_: &str) -> String {
        "https://api.anthropic.com/v1/messages".to_string()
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
