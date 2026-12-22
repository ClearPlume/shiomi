use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::{ChatGPT, Claude, DeepSeek, Gemini, Grok, MiMo};
use crate::protocol::chat_completions::{ChatCompletions, ReasoningField};
use crate::protocol::responses::Responses;
use crate::protocol::{ReasoningPlaceholder, Serves};
use crate::provider::{ModelFor, Provider};

#[derive(Clone, Default)]
pub struct OpenRouter(pub super::Credentials);

impl Provider for OpenRouter {
    const NAME: &'static str = "OpenRouter";
    const KEY_ENV: &'static str = "OPEN_ROUTER_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        load_models("https://openrouter.ai/api/v1/models")
    }
}

fn load_models(url: &str) -> Result<Vec<ModelInfo>, Error> {
    #[derive(serde::Deserialize)]
    struct Page {
        data: Vec<super::models::Entry>,
        total_count: Option<usize>,
        links: Option<Links>,
    }
    #[derive(serde::Deserialize)]
    struct Links {
        next: Option<String>,
    }

    let started = std::time::Instant::now();
    let mut models = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut next = url.to_owned();
    let mut total = None;
    loop {
        if !seen.insert(next.clone()) {
            return Err(Error::Protocol("repeated OpenRouter page".into()));
        }
        let page: Page = super::models::get(ureq::get(&next), started)?;
        models.extend(page.data.into_iter().map(ModelInfo::from));
        if let Some(count) = page.total_count {
            if total.replace(count).is_some_and(|old| old != count) {
                return Err(Error::Protocol("OpenRouter model count changed during refresh".into()));
            }
        }
        let Some(link) = page.links.and_then(|links| links.next) else { break };
        // Keep the original endpoint even when the server supplies an absolute link.
        let (base, query) = link
            .split_once('?')
            .ok_or_else(|| Error::Protocol("invalid OpenRouter page link".into()))?;
        if !base.is_empty() && base != url && base != "/api/v1/models" {
            return Err(Error::Protocol("unexpected OpenRouter page endpoint".into()));
        }
        next = format!("{url}?{query}");
    }
    if total.is_some_and(|count| count != models.len()) {
        return Err(Error::Protocol("incomplete OpenRouter model list".into()));
    }
    super::models::validate(models)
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

#[test]
fn list_models_checks_top_level_links_and_total() {
    let (result, requests) = super::models::replay(
        &[
            r#"{"data":[{"id":"a/b","canonical_slug":"other","links":{}}],"total_count":2,"links":{"next":"/api/v1/models?page=2"}}"#,
            r#"{"data":[{"id":"c/d"}],"links":{"next":null}}"#,
        ],
        load_models,
    );
    let list = result.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "a/b");
    assert!(requests[1].contains("/models?page=2"));
    assert!(!requests[0].to_ascii_lowercase().contains("authorization"));
    for bad in [
        r#"{"data":[],"total_count":1}"#,
        r#"{"data":[],"links":{"next":"https://example.org/?x=1"}}"#,
    ] {
        assert!(super::models::replay(&[bad], load_models).0.is_err());
    }
}
