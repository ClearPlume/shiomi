use crate::role::Role;
use chrono::{DateTime, Local};
use clap::ValueEnum;

#[allow(unused)]
#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Reasoning {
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
