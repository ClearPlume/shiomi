pub mod approval;
use crate::error::Error;
use crate::tool::{RegisteredTool, ToolSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Disabled,
    #[default]
    Ask,
    Allow,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    tools: BTreeMap<String, Policy>,
}

#[derive(Default)]
struct Resources {
    path: Option<PathBuf>,
    settings: Mutex<Settings>,
    tools: Vec<RegisteredTool>,
    running: RwLock<()>,
}

#[derive(Clone, Default)]
pub struct Shiomi(Arc<Resources>);

impl Shiomi {
    pub fn open(path: PathBuf, tools: Vec<RegisteredTool>) -> Result<Self, Error> {
        let settings = match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| Error::Session(format!("{}: {e}", path.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(e.into()),
        };
        for (i, tool) in tools.iter().enumerate() {
            if tools[..i].iter().any(|other| other.spec.name == tool.spec.name) {
                return Err(Error::Session(format!("工具重名: {}", tool.spec.name)));
            }
        }
        Ok(Self(Arc::new(Resources {
            path: Some(path),
            settings: Mutex::new(settings),
            tools,
            ..Default::default()
        })))
    }

    pub(crate) fn running(&self) -> std::sync::RwLockReadGuard<'_, ()> {
        self.0.running.read().unwrap()
    }

    pub fn policy(&self, name: &str) -> Policy {
        self.0.settings.lock().unwrap().tools.get(name).copied().unwrap_or_default()
    }

    pub(crate) fn enabled(&self, name: &str) -> Option<&RegisteredTool> {
        self.0.tools.iter().find(|t| t.spec.name == name && self.policy(name) != Policy::Disabled)
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.0
            .tools
            .iter()
            .filter(|t| self.policy(&t.spec.name) != Policy::Disabled)
            .map(|t| t.spec.clone())
            .collect()
    }

    pub fn set_policy(&self, name: &str, policy: Policy) -> Result<(), Error> {
        let _idle = self
            .0
            .running
            .try_write()
            .map_err(|_| Error::Session("运行期间不能修改工具设置".into()))?;
        self.save([(name, policy)])
    }

    fn save<'a>(&self, changes: impl IntoIterator<Item = (&'a str, Policy)>) -> Result<(), Error> {
        let mut current = self.0.settings.lock().unwrap();
        let mut next = current.clone();
        next.tools.extend(changes.into_iter().map(|(name, p)| (name.to_owned(), p)));
        if current.tools == next.tools {
            return Ok(());
        }
        let path = self.0.path.as_ref().ok_or_else(|| Error::Session("未指定配置文件".into()))?;
        let text = toml::to_string(&next).map_err(|e| Error::Session(e.to_string()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_added_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let written = file.write_all(text.as_bytes()).and_then(|_| file.sync_all());
        drop(file);
        if let Err(e) = written.and_then(|_| fs::rename(&temp, path)) {
            let _ = fs::remove_file(temp);
            return Err(e.into());
        }
        *current = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policies_are_shared_persistent_and_locked_during_flight() {
        let path = std::env::temp_dir().join(format!("shiomi-policy-{}.toml", std::process::id()));
        let app = Shiomi::open(path.clone(), vec![]).unwrap();
        assert_eq!(app.policy("ping"), Policy::Ask);
        let other = app.clone();
        app.set_policy("ping", Policy::Allow).unwrap();
        assert_eq!(other.policy("ping"), Policy::Allow);
        let active = other.running();
        assert!(app.set_policy("ping", Policy::Disabled).is_err());
        drop(active);
        app.set_policy("ping", Policy::Disabled).unwrap();
        assert_eq!(Shiomi::open(path.clone(), vec![]).unwrap().policy("ping"), Policy::Disabled);
        fs::remove_file(path).unwrap();
    }
}
