use crate::catalog::Catalogs;
use crate::engine::Engine;
use crate::protocol::ProtocolId;
use crate::provider::ProviderId;
use crate::request::Reasoning;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    provider: ProviderId,
    model: String,
    protocol: Option<ProtocolId>,
    #[serde(default)]
    reasoning: Reasoning,
}

#[derive(Clone)]
pub struct ResolvedPreset {
    pub engine: Engine,
    pub reasoning: Reasoning,
}

impl ResolvedPreset {
    pub(super) fn resolve(catalogs: &Catalogs, configured: toml::Value) -> Result<Self, String> {
        let preset: Preset = serde_path_to_error::deserialize(configured).map_err(|error| {
            // Only show field names from the schema. The raw parsing error may include values.
            match error.path().iter().next() {
                Some(serde_path_to_error::Segment::Map { key }) if ["provider", "model", "protocol", "reasoning"].contains(&key.as_str()) => {
                    format!("预设字段 {key} 无效")
                }
                _ => "预设配置无效，请检查 provider、model、protocol 和 reasoning".to_owned(),
            }
        })?;
        let engine = Engine::resolve(catalogs, preset.provider, &preset.model, preset.protocol).map_err(|error| error.to_string())?;
        Ok(Self {
            engine,
            reasoning: preset.reasoning,
        })
    }
}
