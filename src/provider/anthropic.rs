use crate::catalog::ModelInfo;
use crate::error::Error;
use crate::model::Claude;
use crate::protocol::Serves;
use crate::protocol::messages::Messages;
use crate::provider::{ModelFor, Provider};
use crate::request::Reasoning;
use serde::Serialize;

#[derive(Clone, Default)]
pub struct Anthropic(pub super::Credentials);

impl Provider for Anthropic {
    const NAME: &'static str = "Anthropic";
    const KEY_ENV: &'static str = "ANTHROPIC_API_KEY";

    fn key(&self) -> Result<&str, Error> {
        self.0.key()
    }

    fn models(&self) -> Result<Vec<ModelInfo>, Error> {
        load_models("https://api.anthropic.com/v1/models", self.key()?)
    }
}

fn load_models(url: &str, key: &str) -> Result<Vec<ModelInfo>, Error> {
    #[derive(serde::Deserialize)]
    struct Page {
        data: Vec<Entry>,
        has_more: bool,
        last_id: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Entry {
        id: String,
        display_name: Option<String>,
        created_at: Option<chrono::DateTime<chrono::Utc>>,
    }

    let started = std::time::Instant::now();
    let mut models = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let auth = super::sensitive(key)?;
    let request = || {
        ureq::get(url)
            .header("x-api-key", auth.clone())
            .header("anthropic-version", "2023-06-01")
            .query("limit", "100")
    };
    let mut next = request();
    loop {
        let page: Page = super::models::get(next, started)?;
        models.extend(page.data.into_iter().map(|entry| ModelInfo {
            id: entry.id,
            name: entry.display_name,
            description: None,
            created_at: entry.created_at,
        }));
        if !page.has_more {
            break;
        }
        let id = page
            .last_id
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| Error::Protocol("missing Anthropic last_id".into()))?;
        next = request().query("after_id", &id);
        if !seen.insert(id) {
            return Err(Error::Protocol("repeated Anthropic last_id".into()));
        }
    }
    super::models::validate(models)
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

#[derive(Serialize)]
pub struct ThinkingField {
    thinking: ThinkingConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<OutputConfig>,
}

#[derive(Serialize)]
struct ThinkingConfig {
    r#type: &'static str,
}

#[derive(Serialize)]
struct OutputConfig {
    effort: ReasoningEffort,
}

#[derive(Serialize)]
#[allow(unused)]
#[serde(rename_all = "lowercase")]
enum ReasoningEffort {
    Max,
    XHigh,
    High,
    Medium,
    Low,
}

impl From<Reasoning> for ThinkingField {
    fn from(reasoning: Reasoning) -> Self {
        match reasoning {
            Reasoning::Max => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Max,
                }),
            },
            Reasoning::Medium => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::High,
                }),
            },
            Reasoning::Low => Self {
                thinking: ThinkingConfig { r#type: "adaptive" },
                output_config: Some(OutputConfig {
                    effort: ReasoningEffort::Low,
                }),
            },
            Reasoning::None => Self {
                thinking: ThinkingConfig { r#type: "disabled" },
                output_config: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    mod messages {
        use crate::protocol::json;
        use crate::provider::anthropic::ThinkingField;
        use crate::request::Reasoning;

        #[test]
        fn reasoning_max() {
            let field: ThinkingField = Reasoning::Max.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"max"}}"#,
            );
        }

        #[test]
        fn reasoning_medium() {
            let field: ThinkingField = Reasoning::Medium.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"high"}}"#,
            );
        }

        #[test]
        fn reasoning_low() {
            let field: ThinkingField = Reasoning::Low.into();
            assert_eq!(
                json::to_string(&field).unwrap(),
                r#"{"thinking":{"type":"adaptive"},"output_config":{"effort":"low"}}"#,
            );
        }

        #[test]
        fn no_reasoning() {
            let field: ThinkingField = Reasoning::None.into();
            assert_eq!(json::to_string(&field).unwrap(), r#"{"thinking":{"type":"disabled"}}"#);
        }
    }
}

#[test]
fn list_models_uses_last_id_only_when_more() {
    let load = |url: &str| load_models(url, "fake");
    let (result, requests) = super::models::replay(
        &[
            r#"{"data":[{"id":"a","display_name":"A","created_at":"2026-01-01T00:00:00Z"}],"has_more":true,"last_id":"a"}"#,
            r#"{"data":[{"id":"b"}],"has_more":false,"last_id":"b"}"#,
        ],
        load,
    );
    let list = result.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].created_at.unwrap().timestamp(), 1767225600);
    assert!(requests[1].contains("limit=100&after_id=a"));
    assert!(requests[1].to_ascii_lowercase().contains("x-api-key: fake"));
    assert!(requests[1].to_ascii_lowercase().contains("anthropic-version: 2023-06-01"));
    assert!(super::models::replay(&[r#"{"data":[],"has_more":true}"#], load).0.is_err());
}
