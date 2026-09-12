use crate::request::Message;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
#[allow(unused)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn says(self, content: &str) -> Message {
        Message::new(self, content.trim())
    }
}
