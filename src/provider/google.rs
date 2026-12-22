use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::Gemini;
use crate::protocol::generate_content::GenerateContent;
use crate::protocol::generate_content::request::ThinkingField;
use crate::protocol::interaction::Interaction;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};
use ureq::http::HeaderValue;

#[derive(Clone, Default)]
pub struct Google(pub super::Credentials);

impl Provider for Google {
    const NAME: &'static str = "Google";
    const KEY_ENV: &'static str = "GOOGLE_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        load_models("https://generativelanguage.googleapis.com/v1beta/models", self.key()?)
    }
}

fn load_models(url: &str, key: &str) -> Result<Vec<ModelInfo>, Error> {
    #[derive(serde::Deserialize)]
    struct Page {
        models: Vec<Entry>,
        #[serde(rename = "nextPageToken")]
        next: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Entry {
        name: String,
        #[serde(rename = "displayName")]
        display_name: Option<String>,
        description: Option<String>,
    }

    let started = std::time::Instant::now();
    let mut models = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let auth = super::sensitive(key)?;
    let request = || ureq::get(url).header("x-goog-api-key", auth.clone()).query("pageSize", "1000");
    let mut next = request();
    loop {
        let page: Page = super::models::get(next, started)?;
        models.extend(page.models.into_iter().map(|entry| ModelInfo {
            id: entry.name,
            name: entry.display_name,
            description: entry.description,
            created_at: None,
        }));
        let Some(token) = page.next.filter(|s| !s.is_empty()) else { break };
        next = request().query("pageToken", &token);
        if !seen.insert(token) {
            return Err(Error::Protocol("repeated Google page token".into()));
        }
    }
    super::models::validate(models)
}

impl Serves<GenerateContent> for Google {
    type Reasoning = ThinkingField;

    fn url(model: &str) -> String {
        let model = model.strip_prefix("models/").unwrap_or(model);
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse")
    }

    fn headers(&self) -> Result<Vec<(&'static str, HeaderValue)>, Error> {
        Ok(vec![("x-goog-api-key", crate::provider::sensitive(self.key()?)?)])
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

#[test]
fn list_models_follows_tokens_and_rejects_failed_pages() {
    let first = r#"{"models":[{"name":"models/a","displayName":"A","description":"text"}],"nextPageToken":"more"}"#;
    let load = |url: &str| load_models(url, "fake");
    let (result, requests) = super::models::replay(&[first, r#"{"models":[{"name":"models/b"}]}"#], load);
    let list = result.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "models/a");
    assert_eq!(list[0].name.as_deref(), Some("A"));
    assert_eq!(list[1].id, "models/b");
    assert!(requests[1].contains("pageSize=1000&pageToken=more"));
    assert!(requests[1].to_ascii_lowercase().contains("x-goog-api-key: fake"));
    for bad in [first, r#"{"models":[{"displayName":"B"}]}"#] {
        assert!(super::models::replay(&[first, bad], load).0.is_err());
    }
}
