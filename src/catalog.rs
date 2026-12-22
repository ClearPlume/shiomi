use crate::error::Error;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    DeepSeek,
    Google,
    OpenAI,
    OpenRouter,
    Anthropic,
    XAI,
    Xiaomi,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NextPage {
    GoogleToken(String),
    AnthropicAfter(String),
    OpenRouterLink(String),
}

#[derive(Debug)]
pub struct Page {
    pub models: Vec<ModelInfo>,
    pub next: Option<NextPage>,
    pub total_count: Option<usize>,
}

#[derive(Deserialize)]
struct List {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: Option<String>,
    description: Option<String>,
    #[serde(default, with = "chrono::serde::ts_seconds_option")]
    created: Option<DateTime<Utc>>,
}

impl From<Entry> for ModelInfo {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id,
            name: entry.name,
            description: entry.description,
            created_at: entry.created,
        }
    }
}

#[derive(Deserialize)]
struct GoogleList {
    models: Vec<GoogleEntry>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct GoogleEntry {
    name: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicList {
    data: Vec<AnthropicEntry>,
    has_more: bool,
    last_id: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicEntry {
    id: String,
    display_name: Option<String>,
    created_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct RouterList {
    data: Vec<Entry>,
    total_count: Option<usize>,
    links: Option<Links>,
}

#[derive(Deserialize)]
struct Links {
    next: Option<String>,
}

impl ProviderId {
    pub fn parse_page(self, body: &str) -> Result<Page, Error> {
        fn decode<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, Error> {
            serde_json::from_str(body).map_err(|e| Error::Protocol(format!("model list: {e}")))
        }
        let page = match self {
            Self::Google => {
                let list: GoogleList = decode(body)?;
                Page {
                    models: list
                        .models
                        .into_iter()
                        .map(|m| ModelInfo {
                            id: m.name,
                            name: m.display_name,
                            description: m.description,
                            created_at: None,
                        })
                        .collect(),
                    next: list.next_page_token.filter(|t| !t.is_empty()).map(NextPage::GoogleToken),
                    total_count: None,
                }
            }
            Self::Anthropic => {
                let list: AnthropicList = decode(body)?;
                let next = if list.has_more {
                    let id = list
                        .last_id
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| Error::Protocol("missing Anthropic last_id".into()))?;
                    Some(NextPage::AnthropicAfter(id))
                } else {
                    None
                };
                Page {
                    models: list
                        .data
                        .into_iter()
                        .map(|m| ModelInfo {
                            id: m.id,
                            name: m.display_name,
                            description: None,
                            created_at: m.created_at,
                        })
                        .collect(),
                    next,
                    total_count: None,
                }
            }
            Self::OpenRouter => {
                let list: RouterList = decode(body)?;
                Page {
                    models: list.data.into_iter().map(Into::into).collect(),
                    next: list.links.and_then(|links| links.next).map(NextPage::OpenRouterLink),
                    total_count: list.total_count,
                }
            }
            Self::DeepSeek | Self::OpenAI | Self::XAI | Self::Xiaomi => {
                let list: List = decode(body)?;
                Page {
                    models: list.data.into_iter().map(Into::into).collect(),
                    next: None,
                    total_count: None,
                }
            }
        };
        if page.models.iter().any(|m| m.id.trim().is_empty()) {
            return Err(Error::Protocol("empty model ID".into()));
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProviderId::*;

    #[test]
    fn preserves_ids_and_ignores_capabilities() {
        let page = DeepSeek
            .parse_page(r#"{"data":[{"id":"deepseek-flash","name":"DeepSeek-V4.1-Flash","effort":{}}]}"#)
            .unwrap();
        assert_eq!(page.models[0].name.as_deref(), Some("DeepSeek-V4.1-Flash"));
        assert_eq!(page.models[0].id, "deepseek-flash");
        assert_eq!(page.models[0].created_at, None);
        let page = Xiaomi.parse_page(r#"{"data":[{"id":"mimo-v2.5-asr"}]}"#).unwrap();
        assert_eq!(page.models[0].name, None);
        let page = Google
            .parse_page(r#"{"models":[{"name":"models/a","displayName":"A","description":"text"}],"nextPageToken":"token"}"#)
            .unwrap();
        assert_eq!(page.models[0].id, "models/a");
        assert_eq!(page.models[0].name.as_deref(), Some("A"));
        assert_eq!(page.next, Some(NextPage::GoogleToken("token".into())));
    }

    #[test]
    fn seconds_and_rfc3339_represent_the_same_instant() {
        let page = Anthropic
            .parse_page(r#"{"data":[{"id":"a","display_name":"A","created_at":"2026-01-01T00:00:00Z"}],"has_more":true,"last_id":"a"}"#)
            .unwrap();
        assert_eq!(page.next, Some(NextPage::AnthropicAfter("a".into())));
        for provider in [OpenAI, XAI, OpenRouter] {
            let list = provider
                .parse_page(r#"{"data":[{"id":"a","aliases":["b"],"created":1767225600}]}"#)
                .unwrap();
            assert_eq!(list.models.len(), 1);
            assert_eq!(list.models[0].created_at.unwrap(), page.models[0].created_at.unwrap());
        }
    }

    #[test]
    fn router_uses_id_and_top_level_links() {
        let page = OpenRouter
            .parse_page(r#"{"data":[{"id":"a/b","canonical_slug":"other","links":{}}],"total_count":2,"links":{"next":"/next"}}"#)
            .unwrap();
        assert_eq!(page.models[0].id, "a/b");
        assert_eq!(page.total_count, Some(2));
        assert_eq!(page.next, Some(NextPage::OpenRouterLink("/next".into())));
    }

    #[test]
    fn rejects_broken_pages_as_a_whole() {
        assert!(Anthropic.parse_page(r#"{"data":[],"has_more":true}"#).is_err());
        assert!(Google.parse_page(r#"{"models":[{"name":"models/a"},{"displayName":"B"}]}"#).is_err());
        assert!(OpenAI.parse_page(r#"{"data":[{"id":" "}]}"#).is_err());
        assert!(DeepSeek.parse_page(r#"{"data":[]} garbage"#).is_err());
    }
}
