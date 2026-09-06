use crate::model::Gemini;
use crate::protocol::generate_content::GenerateContent;
use crate::protocol::interaction::Interaction;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};

pub struct Google;

impl Provider for Google {
    const NAME: &'static str = "Google";
    const KEY_ENV: &'static str = "GOOGLE_API_KEY";
}

impl Serves<GenerateContent> for Google {
    type Reasoning = ReasoningPlaceholder;

    fn url(model: &str) -> String {
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent")
    }
}

impl Serves<Interaction> for Google {
    type Reasoning = ReasoningPlaceholder;

    fn url(_: &str) -> String {
        "https://generativelanguage.googleapis.com/v1beta/interactions".to_string()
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
