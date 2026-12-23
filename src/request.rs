use crate::role::Role;
use chrono::{DateTime, Local};
use clap::ValueEnum;

#[derive(Debug, Default, Clone, Copy, ValueEnum, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reasoning {
    #[default]
    Default,
    Max,
    Medium,
    Low,
    None,
}

#[derive(Clone)]
pub struct Message {
    pub role: Role,
    pub content: String,
    pub reasoning: Option<String>,
    pub timestamp: DateTime<Local>,
}

impl Message {
    pub fn new(role: Role, content: impl ToString) -> Self {
        Self {
            role,
            content: content.to_string(),
            reasoning: None,
            timestamp: Local::now(),
        }
    }
}
