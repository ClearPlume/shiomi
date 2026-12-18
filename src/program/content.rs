use crate::tool::ToolCall;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Element {
    pub content: Content,
    pub echo: Option<Value>,
}

#[derive(Serialize)]
pub enum Content {
    Text(String),
    Reasoning(String),
    ToolCall(ToolCall),
}
