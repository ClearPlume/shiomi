use crate::program::launch::Launch;
use serde::Serialize;
use std::path::PathBuf;

pub mod content;
pub mod launch;

#[derive(Default, Serialize)]
pub struct Program {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<Binding>,
    pub launches: Vec<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct Binding {
    pub provider: String,
    pub protocol: String,
    pub model: String,
}

impl Program {
    pub fn new(binding: Binding) -> Self {
        Self {
            binding: Some(binding),
            ..Self::default()
        }
    }
}
