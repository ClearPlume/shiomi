use crate::program::launch::Launch;
use crate::tool::ToolSpec;
use serde::Serialize;
use std::path::PathBuf;

pub mod content;
pub mod launch;

#[derive(Serialize)]
pub struct Program {
    pub binding: Binding,
    pub briefing: String,
    pub launches: Vec<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct Binding {
    pub provider: String,
    pub protocol: String,
    pub model: String,
    pub tools: Vec<ToolSpec>,
}

impl Program {
    pub fn new(binding: Binding, briefing: String) -> Self {
        Self {
            binding,
            briefing,
            launches: Vec::new(),
            origin: None,
        }
    }
}
