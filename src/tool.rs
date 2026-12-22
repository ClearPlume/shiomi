pub mod describe;
mod files;
pub mod get_time;

use crate::tool::describe::{ArgumentsInfo, summary};
use schemars::{JsonSchema, schema_for};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

pub trait Tool {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;

    type Args: DeserializeOwned + JsonSchema;
    type Output: Serialize;

    fn invoke(&self, cwd: &Path, args: Self::Args) -> Result<Self::Output, String>;

    fn describe_args(&self, _args: &Self::Args) -> Option<String> {
        None
    }

    fn describe_output(&self, _output: &Self::Output) -> Option<String> {
        None
    }
}

pub struct RegisteredTool {
    pub spec: ToolSpec,
    tool: Box<dyn Prepare + Send + Sync>,
}

impl RegisteredTool {
    pub fn new<T: Tool + Send + Sync + 'static>(tool: T) -> Self {
        Self {
            spec: ToolSpec {
                name: T::NAME.into(),
                description: T::DESCRIPTION.into(),
                parameters: schema_for!(T::Args).into(),
            },
            tool: Box::new(tool),
        }
    }

    pub fn prepare(&self, arguments: &str) -> Result<PreparedCall<'_>, Outcome> {
        let value: Value = serde_json::from_str(arguments).map_err(|error| Outcome::InvalidArguments(error.to_string()))?;
        // Serde can also deserialize a struct from a positional array.
        if self.spec.parameters["type"] == "object" && !value.is_object() {
            return Err(Outcome::InvalidArguments("expected a JSON object".into()));
        }
        self.tool.prepare(value).map_err(Outcome::InvalidArguments)
    }
}

trait Prepare {
    fn prepare(&self, value: Value) -> Result<PreparedCall<'_>, String>;
}

impl<T: Tool> Prepare for T {
    fn prepare(&self, value: Value) -> Result<PreparedCall<'_>, String> {
        let args = serde_path_to_error::deserialize(&value).map_err(|error| error.to_string())?;
        let description = match self.describe_args(&args) {
            Some(text) => summary(&text),
            None => ArgumentsInfo::from(value).describe(T::NAME),
        };
        Ok(PreparedCall {
            description,
            invoke: Box::new(move |cwd| {
                let output = self.invoke(cwd, args)?;
                let detail = match serde_json::to_value(&output).map_err(|error| error.to_string())? {
                    Value::String(text) => text,
                    other => other.to_string(),
                };
                let description = self.describe_output(&output).as_deref().map(summary).unwrap_or_else(|| summary(&detail));
                Ok((detail, description))
            }),
        })
    }
}

type Invoke<'a> = dyn FnOnce(&Path) -> Result<(String, String), String> + 'a;

/// Holds the validated arguments until approval. Dropping it has no side effects.
pub struct PreparedCall<'a> {
    pub description: String,
    invoke: Box<Invoke<'a>>,
}

impl PreparedCall<'_> {
    /// Keep the display summary separate from the full outcome sent to the model.
    pub fn resolve(self, cwd: &Path, verdict: Verdict) -> (Outcome, Option<String>) {
        let grant = match verdict {
            Verdict::Deny(note) => return (Outcome::Denied(note), None),
            Verdict::Allow(grant) => grant,
        };
        let (success, detail, description) = match (self.invoke)(cwd) {
            Ok((detail, description)) => (true, detail, description),
            Err(error) => {
                let description = summary(&error);
                (false, error, description)
            }
        };
        (Outcome::Executed { grant, success, detail }, Some(description))
    }
}

#[derive(Clone, Serialize)]
pub struct ToolCall {
    pub identity: String,
    pub id: Option<String>,
    pub name: String,
    pub arguments: String,
    pub description: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct ToolResult {
    pub identity: String,
    pub id: Option<String>,
    pub name: String,
    pub outcome: Outcome,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub enum Outcome {
    Executed { grant: Grant, success: bool, detail: String },
    Denied(Option<String>),
    Aborted,
    Unresolved,
    InvalidArguments(String),
    IncompleteArguments,
}

pub enum Verdict {
    Allow(Grant),
    Deny(Option<String>),
}

#[derive(Clone, Debug, Serialize)]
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
            description: None,
            outcome,
        }
    }
}

#[cfg(test)]
mod tests;

pub fn builtins() -> Vec<RegisteredTool> {
    let mut tools = vec![RegisteredTool::new(get_time::GetTime)];
    tools.extend(files::tools());
    tools
}
