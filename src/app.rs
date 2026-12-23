pub mod approval;
pub mod preflight;
pub mod preset;
use crate::app::preset::ResolvedPreset;
use crate::error::Error;
use crate::tool::{RegisteredTool, ToolSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    #[default]
    Ask,
    Allow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolSettings {
    pub enabled: bool,
    pub policy: Policy,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            policy: Policy::Ask,
        }
    }
}

// Accept the original [tools] name = "disabled" / "ask" / "allow" format.
fn read_tools<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, ToolSettings>, D::Error> {
    #[derive(Deserialize)]
    enum Disabled {
        #[serde(rename = "disabled")]
        Disabled,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Current(ToolSettings),
        Legacy(Policy),
        Off(Disabled),
    }
    let entries = BTreeMap::<String, Entry>::deserialize(d)?;
    Ok(entries
        .into_iter()
        .map(|(name, entry)| {
            let settings = match entry {
                Entry::Current(settings) => settings,
                Entry::Legacy(policy) => ToolSettings {
                    policy,
                    ..Default::default()
                },
                Entry::Off(_) => ToolSettings {
                    enabled: false,
                    ..Default::default()
                },
            };
            (name, settings)
        })
        .collect())
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_preset: Option<String>,
    // Validate each preset independently after the catalogs are available.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    presets: BTreeMap<String, toml::Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    providers: BTreeMap<crate::provider::ProviderId, ProviderSettings>,
    #[serde(default)]
    system: SystemSettings,
    #[serde(default, deserialize_with = "read_tools")]
    tools: BTreeMap<String, ToolSettings>,
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ProviderSettings {
    api_key: Option<String>,
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SystemSettings {
    files: Vec<String>,
}

#[derive(Default)]
struct Resources {
    home: Option<PathBuf>,
    settings: Mutex<Settings>,
    tools: Vec<RegisteredTool>,
    catalogs: RwLock<Option<crate::catalog::Catalogs>>,
    presets: RwLock<BTreeMap<String, Result<ResolvedPreset, String>>>,
    catalog_refresh: Mutex<()>,
    running: RwLock<()>,
}

fn read_settings(path: &Path) -> Result<Settings, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.into()),
    };
    toml::from_str(&text).map_err(|e| {
        // The source line and deserializer message may contain a literal API key.
        let line = e
            .span()
            .map_or(1, |r| text.as_bytes()[..r.start].iter().filter(|&&c| c == b'\n').count() + 1);
        Error::Session(format!("{} 第 {line} 行配置无效", path.display()))
    })
}

impl Settings {
    fn resolve_presets(&self, catalogs: &crate::catalog::Catalogs) -> BTreeMap<String, Result<ResolvedPreset, String>> {
        self.presets
            .iter()
            .map(|(name, value)| (name.clone(), ResolvedPreset::resolve(catalogs, value.clone())))
            .collect()
    }
}

#[derive(Clone, Default)]
pub struct Shiomi(Arc<Resources>);

impl Shiomi {
    pub fn catalogs(&self) -> Option<crate::catalog::Catalogs> {
        self.0.catalogs.read().unwrap().clone()
    }

    pub fn presets(&self) -> BTreeMap<String, Result<ResolvedPreset, String>> {
        self.0.presets.read().unwrap().clone()
    }

    pub fn default_preset(&self) -> Result<ResolvedPreset, Error> {
        let settings = self.0.settings.lock().unwrap();
        let name = settings
            .default_preset
            .as_deref()
            .ok_or_else(|| Error::Session("未配置默认预设（default_preset）".into()))?;
        match self.0.presets.read().unwrap().get(name) {
            Some(Ok(preset)) => Ok(preset.clone()),
            Some(Err(reason)) => Err(Error::Session(format!("默认预设 {name:?} 无法使用 · {reason}"))),
            None => Err(Error::Session(format!("找不到默认预设 {name:?}"))),
        }
    }

    pub fn resolve_preset(&self, name: &str) -> Result<ResolvedPreset, Error> {
        match self.0.presets.read().unwrap().get(name) {
            Some(Ok(preset)) => Ok(preset.clone()),
            Some(Err(reason)) => Err(Error::Session(format!("预设 {name:?} 无法使用 · {reason}"))),
            None => Err(Error::Session(format!("找不到预设 {name:?}"))),
        }
    }

    pub fn resolve_model(&self, provider: crate::provider::ProviderId, model: &str) -> Result<crate::engine::Engine, Error> {
        let catalogs = self.0.catalogs.read().unwrap();
        crate::engine::Engine::resolve(
            catalogs.as_ref().ok_or_else(|| Error::Session("模型目录不可用".into()))?,
            provider,
            model,
            None,
        )
    }

    pub fn catalog_view(&self, provider: crate::provider::ProviderId) -> Result<crate::catalog::CatalogView, Error> {
        self.0
            .catalogs
            .read()
            .unwrap()
            .as_ref()
            .map(|c| c.view(provider))
            .ok_or_else(|| Error::Session("模型目录不可用".into()))
    }

    pub fn refresh_catalog(&self, provider: crate::provider::ProviderId) -> Result<crate::catalog::CatalogView, Error> {
        // Keep the cached view readable during network I/O and serialize cache replacements.
        let _refresh = self.0.catalog_refresh.lock().unwrap();
        let mut copy = self.catalogs().ok_or_else(|| Error::Session("模型目录不可用".into()))?;
        copy.refresh(provider);
        let mut catalogs = self.0.catalogs.write().unwrap();
        let catalogs = catalogs.as_mut().unwrap();
        catalogs.replace_provider(copy, provider);
        let settings = self.0.settings.lock().unwrap();
        *self.0.presets.write().unwrap() = settings.resolve_presets(catalogs);
        Ok(catalogs.view(provider))
    }

    pub fn reload_presets(&self) -> Result<(), Error> {
        let path = self
            .home()
            .ok_or_else(|| Error::Session("未指定实例工作区".into()))?
            .join("settings.toml");
        let catalogs = self.0.catalogs.read().unwrap();
        let catalogs = catalogs.as_ref().ok_or_else(|| Error::Session("模型目录不可用".into()))?;
        let mut settings = self.0.settings.lock().unwrap();
        let loaded = read_settings(&path)?;
        let resolved = loaded.resolve_presets(catalogs);
        settings.presets = loaded.presets;
        settings.default_preset = loaded.default_preset;
        *self.0.presets.write().unwrap() = resolved;
        Ok(())
    }

    pub fn resolve_home(path: Option<PathBuf>) -> Result<PathBuf, Error> {
        let path = path.unwrap_or_else(|| PathBuf::from("~/.shiomi"));
        if path.as_os_str().is_empty() {
            return Err(Error::Session("--home 不能为空".into()));
        }
        if let Ok(relative) = path.strip_prefix("~") {
            let user = std::env::home_dir().ok_or_else(|| Error::Session("无法确定用户目录，请指定 --home".into()))?;
            return Ok(user.join(relative));
        }
        Ok(path)
    }

    pub fn home(&self) -> Option<&Path> {
        self.0.home.as_deref()
    }

    pub fn open(home: PathBuf, tools: Vec<RegisteredTool>) -> Result<Self, Error> {
        let home = std::path::absolute(home)?;
        let path = home.join("settings.toml");
        let settings = read_settings(&path)?;
        for (i, tool) in tools.iter().enumerate() {
            if tools[..i].iter().any(|other| other.spec.name == tool.spec.name) {
                return Err(Error::Session(format!("工具重名: {}", tool.spec.name)));
            }
        }
        Ok(Self(Arc::new(Resources {
            home: Some(home),
            settings: Mutex::new(settings),
            tools,
            ..Default::default()
        })))
    }

    pub fn provider<V: crate::catalog::CatalogProvider>(&self, build: fn(crate::provider::Credentials) -> V) -> V {
        let settings = self.0.settings.lock().unwrap();
        let raw = settings.providers.get(&V::ID).and_then(|p| p.api_key.as_deref());
        build(crate::provider::Credentials::resolve(raw))
    }

    pub fn environment(&self) -> Result<crate::program::launch::Environment, Error> {
        let home = self.home().ok_or_else(|| Error::Session("未指定实例工作区".into()))?;
        Ok(crate::program::launch::Environment {
            home: home.to_owned(),
            cwd: home.to_owned(),
        })
    }

    pub fn briefing(&self) -> Result<String, Error> {
        let home = self.home().ok_or_else(|| Error::Session("未指定实例工作区".into()))?;
        crate::prompt::briefing(home, &self.system_files())
    }

    pub(crate) fn running(&self) -> std::sync::RwLockReadGuard<'_, ()> {
        self.0.running.read().unwrap()
    }

    pub fn tool_names(&self) -> impl Iterator<Item = &str> {
        self.0.tools.iter().map(|tool| tool.spec.name.as_str())
    }

    pub fn settings(&self, name: &str) -> ToolSettings {
        self.0.settings.lock().unwrap().tools.get(name).copied().unwrap_or_default()
    }

    pub(crate) fn enabled(&self, name: &str) -> Option<&RegisteredTool> {
        self.0.tools.iter().find(|t| t.spec.name == name && self.settings(name).enabled)
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.0
            .tools
            .iter()
            .filter(|t| self.settings(&t.spec.name).enabled)
            .map(|t| t.spec.clone())
            .collect()
    }

    pub fn set_settings(&self, name: &str, settings: ToolSettings) -> Result<(), Error> {
        self.update_settings(|next| {
            next.tools.insert(name.to_owned(), settings);
        })
    }

    pub fn system_files(&self) -> Vec<String> {
        self.0.settings.lock().unwrap().system.files.clone()
    }

    pub fn set_system_files(&self, files: Vec<String>) -> Result<(), Error> {
        for file in &files {
            crate::prompt::validate(file)?;
        }
        self.update_settings(|next| next.system.files = files)
    }

    fn update_settings(&self, update: impl FnOnce(&mut Settings)) -> Result<(), Error> {
        let _idle = self
            .0
            .running
            .try_write()
            .map_err(|_| Error::Session("运行期间不能修改全局设置".into()))?;
        let mut current = self.0.settings.lock().unwrap();
        let mut next = current.clone();
        update(&mut next);
        if *current == next {
            return Ok(());
        }
        let path = self
            .home()
            .ok_or_else(|| Error::Session("未指定实例工作区".into()))?
            .join("settings.toml");
        let text = toml::to_string(&next).map_err(|e| Error::Session(e.to_string()))?;
        crate::replace_file(&path, text.as_bytes())?;
        *current = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_defaults_to_shiomi_and_expands_only_a_leading_tilde_component() {
        let user = std::env::home_dir().unwrap();
        assert_eq!(Shiomi::resolve_home(None).unwrap(), user.join(".shiomi"));
        assert_eq!(
            Shiomi::resolve_home(Some("~/.shiomi/Sakura".into())).unwrap(),
            user.join(".shiomi/Sakura")
        );
        assert_eq!(Shiomi::resolve_home(Some("~other".into())).unwrap(), PathBuf::from("~other"));
        assert!(Shiomi::resolve_home(Some(PathBuf::new())).is_err());
    }

    #[test]
    fn policies_are_shared_persistent_and_locked_during_flight() {
        let home = std::env::temp_dir().join(format!("shiomi-policy-{}", std::process::id()));
        let path = home.join("settings.toml");
        let app = Shiomi::open(home.clone(), vec![]).unwrap();
        let other = app.clone();
        let mut settings = app.settings("ping");
        assert!(settings.enabled);
        assert_eq!(settings.policy, Policy::Ask);
        settings.policy = Policy::Allow;
        app.set_settings("ping", settings).unwrap();
        assert_eq!(other.settings("ping"), settings);
        let active = other.running();
        settings.enabled = false;
        assert!(app.set_settings("ping", settings).is_err());
        drop(active);
        app.set_settings("ping", settings).unwrap();
        assert_eq!(Shiomi::open(home.clone(), vec![]).unwrap().settings("ping"), settings);
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(app.set_settings("ping", ToolSettings::default()).is_err());
        assert_eq!(other.settings("ping"), settings);
        fs::remove_dir(path).unwrap();
        fs::remove_dir(home).unwrap();
    }
}

#[test]
fn provider_settings_survive_edits_and_authentication_uses_the_resolved_key() {
    use crate::protocol::{Serves, generate_content::GenerateContent, messages::Messages};
    use crate::provider::{Provider, deepseek::DS, google::Google};
    let home = std::env::temp_dir().join(format!("shiomi-credentials-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let path = home.join("settings.toml");
    fs::write(&path, "[providers.deepseek]\napi_key = 'literal'\n[providers.google]\napi_key = '$OS'\n").unwrap();
    let app = Shiomi::open(home.clone(), vec![]).unwrap();
    let ds = app.provider(DS);
    let headers = <DS as Serves<Messages>>::headers(&ds.clone()).unwrap();
    assert_eq!(headers[0].1, "Bearer literal");
    assert!(headers[0].1.is_sensitive());
    let google = app.provider(Google);
    if let Ok(value) = std::env::var("OS") {
        assert_eq!(google.key().unwrap(), value.trim());
        let headers = <Google as Serves<GenerateContent>>::headers(&google).unwrap();
        assert_eq!(headers[0].0, "x-goog-api-key");
        assert_eq!(headers[0].1, value.trim());
    }
    app.set_system_files(vec!["extra.md".into()]).unwrap();
    app.set_settings(
        "test",
        ToolSettings {
            enabled: false,
            policy: Policy::Ask,
        },
    )
    .unwrap();
    let saved: Settings = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.providers[&crate::provider::ProviderId::Google].api_key.as_deref(), Some("$OS"));
    assert_eq!(
        saved.providers[&crate::provider::ProviderId::DeepSeek].api_key.as_deref(),
        Some("literal")
    );
    fs::write(&path, "[providers.google]\napi_key = 'hidden").unwrap();
    assert!(!Shiomi::open(home.clone(), vec![]).err().unwrap().to_string().contains("hidden"));
    fs::remove_dir_all(home).unwrap();
}
