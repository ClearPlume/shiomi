use crate::error::Error;
use crate::program::content::Element;
use crate::tool::{ToolCall, ToolResult};
use chrono::{DateTime, Local};
use serde::Serialize;

#[derive(Serialize)]
pub struct Launch {
    pub model: String,
    pub directive: String,
    pub launched: DateTime<Local>,
    pub trajectory: Vec<Burn>,
    pub landing: Option<(Landing, DateTime<Local>)>,
}

#[derive(Serialize)]
pub struct Burn {
    pub served: Option<String>,
    pub output: Vec<Element>,
    pub results: Vec<ToolResult>,
}

#[derive(Serialize)]
pub enum Landing {
    Stop,
    Length,
    ContentFilter,
    Aborted,
    Failed(String),
}

impl Launch {
    pub fn land(self, landing: Landing) -> Self {
        todo!()
    }

    pub fn fail(self, e: Error) -> Result<Self, Error> {
        todo!()
    }

    pub fn pending_calls(&self) -> Option<Vec<ToolCall>> {
        todo!()
    }
}
