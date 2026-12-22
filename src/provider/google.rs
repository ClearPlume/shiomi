use crate::model::Gemini;
use crate::protocol::generate_content::GenerateContent;
use crate::protocol::generate_content::request::ThinkingField;
use crate::protocol::interaction::Interaction;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use ureq::http::HeaderValue;

pub struct Google;

impl Provider for Google {
    const NAME: &'static str = "Google";
    const KEY_ENV: &'static str = "GOOGLE_API_KEY";
}

impl Serves<GenerateContent> for Google {
    type Reasoning = ThinkingField;

    fn url(model: &str) -> String {
        let model = model.strip_prefix("models/").unwrap_or(model);
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse")
    }

    fn headers(key: String) -> Vec<(&'static str, HeaderValue)> {
        let mut headers = Vec::new();

        let mut auth = HeaderValue::from_str(key.as_str()).expect(r"¯\_(ツ)_/¯");
        auth.set_sensitive(true);
        headers.push(("x-goog-api-key", auth));

        headers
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

#[test]
fn generate_url_accepts_catalog_resource_names() {
    let url = <Google as Serves<GenerateContent>>::url("models/example");
    assert_eq!(
        url,
        "https://generativelanguage.googleapis.com/v1beta/models/example:streamGenerateContent?alt=sse"
    );
    assert_eq!(url, <Google as Serves<GenerateContent>>::url("example"));
}
