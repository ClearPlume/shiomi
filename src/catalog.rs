use crate::provider::{
    Provider, anthropic::Anthropic, deepseek::DS, google::Google, open_ai::OpenAI, open_router::OpenRouter, x_ai::xAI, xiaomi::Xiaomi,
};
use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub use crate::provider::ProviderId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

pub trait CatalogProvider: Provider + Clone {
    const ID: ProviderId;
}

impl CatalogProvider for DS {
    const ID: ProviderId = ProviderId::DeepSeek;
}
impl CatalogProvider for Google {
    const ID: ProviderId = ProviderId::Google;
}
impl CatalogProvider for Anthropic {
    const ID: ProviderId = ProviderId::Anthropic;
}
impl CatalogProvider for OpenAI {
    const ID: ProviderId = ProviderId::OpenAI;
}
impl CatalogProvider for OpenRouter {
    const ID: ProviderId = ProviderId::OpenRouter;
}
impl CatalogProvider for xAI {
    const ID: ProviderId = ProviderId::XAI;
}
impl CatalogProvider for Xiaomi {
    const ID: ProviderId = ProviderId::Xiaomi;
}

impl ProviderId {
    pub fn key(self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek",
            Self::Google => "google",
            Self::Anthropic => "anthropic",
            Self::OpenAI => "openai",
            Self::OpenRouter => "openrouter",
            Self::XAI => "xai",
            Self::Xiaomi => "xiaomi",
        }
    }
}

#[derive(Clone)]
pub struct Model<V> {
    provider: V,
    id: String,
}

impl<V> Model<V> {
    pub fn provider(&self) -> &V {
        &self.provider
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    provider: ProviderId,
    updated_at: DateTime<Utc>,
    models: Vec<ModelInfo>,
}

#[derive(Clone)]
pub struct Catalog<V> {
    provider: V,
    path: PathBuf,
    snapshot: Option<Snapshot>,
    error: Option<String>,
}

impl<V: CatalogProvider> Catalog<V> {
    pub fn load(home: &Path, provider: V) -> Self {
        let mut catalog = Self {
            provider,
            path: home.join("cache/models").join(format!("{}.json", V::ID.key())),
            snapshot: None,
            error: None,
        };
        catalog.refresh();
        catalog
    }

    pub fn provider(&self) -> &V {
        &self.provider
    }

    pub fn updated_at(&self) -> Option<DateTime<Utc>> {
        self.snapshot.as_ref().map(|s| s.updated_at)
    }

    pub fn models(&self) -> &[ModelInfo] {
        self.snapshot.as_ref().map_or(&[], |s| &s.models)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn resolve(&self, id: &str) -> Option<Model<V>> {
        let info = self.models().iter().find(|m| m.id == id)?;
        Some(Model {
            provider: self.provider.clone(),
            id: info.id.clone(),
        })
    }

    /// A failed manual refresh keeps an already loaded snapshot, even if the file was removed.
    pub fn refresh(&mut self) {
        match self.fetch_and_save() {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(mut message) => {
                if self.snapshot.is_none() {
                    match self.read_cache() {
                        Ok(snapshot) => self.snapshot = Some(snapshot),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => message.push_str(&format!("; reading {}: {e}", self.path.display())),
                    }
                }
                self.error = Some(message);
            }
        }
    }

    fn fetch_and_save(&self) -> Result<Snapshot, String> {
        let mut models = self.provider.models().map_err(|e| e.to_string())?;
        models.sort_by_key(|m| Reverse(m.created_at));
        let snapshot = Snapshot {
            provider: V::ID,
            updated_at: Utc::now(),
            models,
        };
        let bytes = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
        crate::replace_file(&self.path, &bytes).map_err(|e| format!("writing {}: {e}", self.path.display()))?;
        Ok(snapshot)
    }

    fn read_cache(&self) -> io::Result<Snapshot> {
        let mut snapshot: Snapshot = serde_json::from_slice(&fs::read(&self.path)?)?;
        if snapshot.provider != V::ID || snapshot.models.iter().any(|m| m.id.trim().is_empty()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid model catalog"));
        }
        snapshot.models.sort_by_key(|m| Reverse(m.created_at));
        Ok(snapshot)
    }
}

#[derive(Clone)]
pub struct Catalogs {
    pub deepseek: Catalog<DS>,
    pub google: Catalog<Google>,
    pub anthropic: Catalog<Anthropic>,
    pub openai: Catalog<OpenAI>,
    pub openrouter: Catalog<OpenRouter>,
    pub xai: Catalog<xAI>,
    pub xiaomi: Catalog<Xiaomi>,
}

#[derive(Clone)]
pub struct CatalogView {
    pub models: Vec<ModelInfo>,
    pub updated_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
}

impl<V: CatalogProvider> Catalog<V> {
    fn view(&self) -> CatalogView {
        CatalogView {
            models: self.models().to_vec(),
            updated_at: self.updated_at(),
            error: self.error().map(str::to_owned),
        }
    }
}

pub struct CatalogReport {
    pub provider: ProviderId,
    pub count: Option<usize>,
    pub error: Option<String>,
    pub credential_error: Option<String>,
}

impl Catalogs {
    pub fn view(&self, provider: ProviderId) -> CatalogView {
        match provider {
            ProviderId::DeepSeek => self.deepseek.view(),
            ProviderId::Google => self.google.view(),
            ProviderId::Anthropic => self.anthropic.view(),
            ProviderId::OpenAI => self.openai.view(),
            ProviderId::OpenRouter => self.openrouter.view(),
            ProviderId::XAI => self.xai.view(),
            ProviderId::Xiaomi => self.xiaomi.view(),
        }
    }

    pub fn refresh(&mut self, provider: ProviderId) {
        match provider {
            ProviderId::DeepSeek => self.deepseek.refresh(),
            ProviderId::Google => self.google.refresh(),
            ProviderId::Anthropic => self.anthropic.refresh(),
            ProviderId::OpenAI => self.openai.refresh(),
            ProviderId::OpenRouter => self.openrouter.refresh(),
            ProviderId::XAI => self.xai.refresh(),
            ProviderId::Xiaomi => self.xiaomi.refresh(),
        }
    }

    pub fn replace_provider(&mut self, other: Self, provider: ProviderId) {
        match provider {
            ProviderId::DeepSeek => self.deepseek = other.deepseek,
            ProviderId::Google => self.google = other.google,
            ProviderId::Anthropic => self.anthropic = other.anthropic,
            ProviderId::OpenAI => self.openai = other.openai,
            ProviderId::OpenRouter => self.openrouter = other.openrouter,
            ProviderId::XAI => self.xai = other.xai,
            ProviderId::Xiaomi => self.xiaomi = other.xiaomi,
        }
    }

    pub(crate) fn load(app: &crate::app::Shiomi, report: impl Fn(CatalogReport) + Sync) -> Self {
        fn load<V: CatalogProvider>(
            app: &crate::app::Shiomi,
            build: fn(crate::provider::Credentials) -> V,
            report: &impl Fn(CatalogReport),
        ) -> Catalog<V> {
            let catalog = Catalog::load(app.home().unwrap(), app.provider(build));
            report(CatalogReport {
                provider: V::ID,
                count: catalog.updated_at().map(|_| catalog.models().len()),
                error: catalog.error().map(str::to_owned),
                credential_error: catalog.provider().key().err().map(|error| error.to_string()),
            });
            catalog
        }

        std::thread::scope(|scope| {
            let deepseek = scope.spawn(|| load(app, DS, &report));
            let google = scope.spawn(|| load(app, Google, &report));
            let anthropic = scope.spawn(|| load(app, Anthropic, &report));
            let openai = scope.spawn(|| load(app, OpenAI, &report));
            let openrouter = scope.spawn(|| load(app, OpenRouter, &report));
            let xai = scope.spawn(|| load(app, xAI, &report));
            let xiaomi = scope.spawn(|| load(app, Xiaomi, &report));
            Self {
                deepseek: deepseek.join().unwrap(),
                google: google.join().unwrap(),
                anthropic: anthropic.join().unwrap(),
                openai: openai.join().unwrap(),
                openrouter: openrouter.join().unwrap(),
                xai: xai.join().unwrap(),
                xiaomi: xiaomi.join().unwrap(),
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
