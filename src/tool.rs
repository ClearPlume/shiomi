pub mod describe;

use crate::tool::describe::ArgumentsInfo;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

pub struct Tool {
    pub spec: ToolSpec,
    invoke: Box<dyn Fn(Value) -> Result<String, String> + Send + Sync>,
    describe: Box<dyn Fn(&ArgumentsInfo) -> String + Send + Sync>,
}

#[derive(Clone, Serialize)]
pub struct ToolCall {
    pub identity: String,
    pub id: Option<String>,
    pub name: String,
    pub arguments: String,
}

#[derive(Serialize)]
pub struct ToolResult {
    pub identity: String,
    pub id: Option<String>,
    pub name: String,
    pub outcome: Outcome,
}

#[derive(Serialize)]
pub enum Outcome {
    Executed { grant: Grant, success: bool, detail: String },
    Denied(Option<String>),
    Aborted,
    Unresolved,
    IncompleteArguments,
}

pub enum Verdict {
    Allow(Grant),
    Deny(Option<String>),
}

#[derive(Serialize)]
pub enum Grant {
    Asked,
    Policy,
}

impl ToolResult {
    pub fn new(call: &ToolCall, outcome: Outcome) -> Self {
        Self {
            identity: call.identity.clone(),
            id: call.id.clone(),
            name: call.name.clone(),
            outcome,
        }
    }
}
