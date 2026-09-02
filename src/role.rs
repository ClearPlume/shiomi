use crate::request::Message;
use chrono::Local;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
#[allow(unused)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn says(self, content: &str) -> Message {
        Message {
            role: self,
            content: content.trim().to_string(),
            timestamp: Local::now(),
        }
    }
}
