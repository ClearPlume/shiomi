pub mod approval;
pub mod preflight;
use crate::error::{ConfigError, Error};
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
    #[serde(default)]
    agent: AgentSettings,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    providers: BTreeMap<crate::provider::ProviderId, ProviderSettings>,
    #[serde(default)]
    system: SystemSettings,
    #[serde(default, deserialize_with = "read_tools")]
    tools: BTreeMap<String, ToolSettings>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct AgentSettings {
    name: String,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self { name: "Shiomi".into() }
    }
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
    name: String,
    home: Option<PathBuf>,
    settings: Mutex<Settings>,
    tools: Vec<RegisteredTool>,
    catalogs: Option<crate::catalog::Catalogs>,
    running: RwLock<()>,
}

#[derive(Clone, Default)]
pub struct Shiomi(Arc<Resources>);

impl Shiomi {
    pub fn catalogs(&self) -> Option<&crate::catalog::Catalogs> {
        self.0.catalogs.as_ref()
    }

    pub fn from_env(tools: Vec<RegisteredTool>) -> Result<Self, Error> {
        let app = Self::configured(tools)?;
        crate::prompt::ensure_entry(app.home().unwrap(), app.name())?;
        Ok(app)
    }

    fn configured(tools: Vec<RegisteredTool>) -> Result<Self, Error> {
        let home = match std::env::var_os("AGENT_HOME") {
            Some(path) if path.is_empty() => return Err(ConfigError::NotSet("AGENT_HOME").into()),
            Some(path) => PathBuf::from(path),
            None => std::env::home_dir().ok_or(ConfigError::NotSet("AGENT_HOME"))?.join(".shiomi"),
        };
        Self::open(home, tools)
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn home(&self) -> Option<&Path> {
        self.0.home.as_deref()
    }

    pub fn open(home: PathBuf, tools: Vec<RegisteredTool>) -> Result<Self, Error> {
        let home = std::path::absolute(home)?;
        let path = home.join("settings.toml");
        let settings = match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| {
                // The source line and deserializer message may contain a literal API key.
                let line = e
                    .span()
                    .map_or(1, |r| text.as_bytes()[..r.start].iter().filter(|&&c| c == b'\n').count() + 1);
                Error::Session(format!("{} 第 {line} 行配置无效", path.display()))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(e.into()),
        };
        let name = settings.agent.name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Session(format!("{} 的 agent.name 必须是非空的单行名称", path.display())));
        }
        for (i, tool) in tools.iter().enumerate() {
            if tools[..i].iter().any(|other| other.spec.name == tool.spec.name) {
                return Err(Error::Session(format!("工具重名: {}", tool.spec.name)));
            }
        }
        Ok(Self(Arc::new(Resources {
            name: name.to_owned(),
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
        crate::prompt::briefing(home, self.name(), &self.system_files())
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
    fn instance_name_comes_from_settings_and_survives_saves() {
        let home = std::env::temp_dir().join(format!("shiomi-name-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let open = || Shiomi::open(home.clone(), vec![]);
        assert_eq!(open().unwrap().name(), "Shiomi");
        let path = home.join("settings.toml");
        for name in ["", "  ", "two\\nlines"] {
            fs::write(&path, format!("[agent]\nname = \"{name}\"")).unwrap();
            assert!(open().err().unwrap().to_string().contains("agent.name"));
        }
        fs::write(&path, "[agent]\nname = '潮見 / Sakura'").unwrap();
        let app = open().unwrap();
        assert_eq!(app.name(), "潮見 / Sakura");
        app.set_system_files(vec!["extra.md".into()]).unwrap();
        app.set_settings("ping", ToolSettings::default()).unwrap();
        assert_eq!(open().unwrap().name(), app.name());
        assert_eq!(app.home(), Some(home.as_path()));
        fs::remove_dir_all(home).unwrap();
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
