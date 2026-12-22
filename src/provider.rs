use crate::error::Error;
use std::sync::Arc;

pub mod anthropic;
pub mod deepseek;
pub mod google;
mod models;
pub mod open_ai;
pub mod open_router;
pub mod x_ai;
pub mod xiaomi;

#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

pub trait Provider: Sized {
    const NAME: &'static str;
    const KEY_ENV: &'static str;

    /// Fetch the complete list. A failed page invalidates the whole refresh.
    fn models(&self) -> Result<Vec<crate::catalog::ModelInfo>, Error>;

    fn key(&self) -> Result<&str, Error>;
}

#[derive(Clone)]
pub struct Credentials(Result<Arc<str>, Arc<str>>);

impl Default for Credentials {
    fn default() -> Self {
        Self::invalid("api_key 未配置")
    }
}

impl Credentials {
    pub(crate) fn resolve(config: Option<&str>, default: &str) -> Self {
        Self::read(config, default, |name| std::env::var(name).ok())
    }

    fn read(config: Option<&str>, default: &str, env: impl FnOnce(&str) -> Option<String>) -> Self {
        let value = config.map(str::trim);
        let variable = match value {
            None => Some(default),
            Some(s) => s.strip_prefix('$'),
        };
        let raw = match variable {
            Some(name) if name.is_empty() || name.contains(['=', '\0', '$']) || name.chars().any(char::is_whitespace) => {
                return Self::invalid("无效的密钥环境变量名");
            }
            Some(name) => env(name).unwrap_or_default(),
            None => value.unwrap().to_owned(),
        };
        let key = raw.trim();
        if key.is_empty() {
            return Self::invalid(&format!("{} 未配置", variable.unwrap_or("api_key")));
        }
        if key.bytes().any(|b| b.is_ascii_control()) {
            return Self::invalid("api_key 包含控制字符");
        }
        Self(Ok(key.into()))
    }

    fn invalid(message: &str) -> Self {
        Self(Err(message.into()))
    }

    fn key(&self) -> Result<&str, Error> {
        self.0.as_deref().map_err(|message| Error::Session(message.to_string()))
    }
}

pub(crate) fn sensitive(value: &str) -> Result<ureq::http::HeaderValue, Error> {
    let mut header = ureq::http::HeaderValue::from_bytes(value.as_bytes()).map_err(|_| Error::Session("无效的认证头".into()))?;
    header.set_sensitive(true);
    Ok(header)
}

pub trait ModelFor<P: Provider> {
    fn name(&self) -> &'static str;
}

#[test]
fn credentials_resolve_once_without_fallback_or_interpolation() {
    let read = |value| {
        Credentials::read(value, "DEFAULT", |name| match name {
            "DEFAULT" => Some(" default ".into()),
            "OTHER" => Some("$DEFAULT".into()),
            _ => None,
        })
    };
    assert_eq!(read(None).key().unwrap(), "default");
    assert_eq!(read(Some("$OTHER")).key().unwrap(), "$DEFAULT");
    assert_eq!(read(Some("prefix$OTHER")).key().unwrap(), "prefix$OTHER");
    for bad in ["", "$MISSING", "$", "secret\nother"] {
        let error = read(Some(bad)).key().unwrap_err().to_string();
        assert!(!error.contains("secret"));
    }
}
