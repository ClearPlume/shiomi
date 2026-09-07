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
    pub timestamp: DateTime<Local>,
}
