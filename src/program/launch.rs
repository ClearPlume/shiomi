use crate::error::Error;
use crate::program::content::{Content, Element};
use crate::protocol::StopReason;
use crate::tool::{ToolCall, ToolResult};
use chrono::{DateTime, Local};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Environment {
    pub home: PathBuf,
    pub cwd: PathBuf,
}

impl Environment {
    pub fn set_cwd(&mut self, path: &Path) -> Result<(), Error> {
        let cwd = std::path::absolute(path)?;
        if !cwd.is_dir() {
            return Err(Error::Session(format!("工作目录不存在或不可访问: {}", cwd.display())));
        }
        self.cwd = cwd;
        Ok(())
    }

    pub fn context_after(&self, previous: Option<&Launch>) -> Option<String> {
        if previous.is_some_and(|turn| turn.environment == *self) {
            return None;
        }
        fn escape(path: &Path) -> String {
            path.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        }
        Some(format!(
            "<environment_context>\n  <home>{}</home>\n  <cwd>{}</cwd>\n</environment_context>",
            escape(&self.home),
            escape(&self.cwd)
        ))
    }
}

#[derive(Serialize)]
pub struct Launch {
    pub environment: Environment,
    pub model: String,
    pub reasoning: crate::request::Reasoning,
    pub directive: String,
    pub launched: DateTime<Local>,
    pub trajectory: Vec<Burn>,
    pub landing: Option<(Landing, DateTime<Local>)>,
}

#[derive(Serialize)]
pub struct Burn {
    pub served: Option<String>,
    pub output: Vec<Element>,
    pub stop: StopReason,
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
    pub fn land(mut self, landing: Landing) -> Self {
        self.landing = Some((landing, Local::now()));
        self
    }

    pub fn fail(self, e: Error) -> Result<Self, Error> {
        Ok(self.land(Landing::Failed(e.to_string())))
    }

    /// Calls in the latest burn that have no corresponding result yet.
    pub fn pending_calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.trajectory.last().into_iter().flat_map(|burn| {
            burn.output.iter().filter_map(move |element| {
                let Content::ToolCall(call) = &element.content else {
                    return None;
                };
                (!burn.results.iter().any(|result| result.identity == call.identity)).then_some(call)
            })
        })
    }
}

#[test]
fn context_contains_only_escaped_home_and_cwd() {
    let env = Environment {
        home: "/A&B".into(),
        cwd: "/<project>".into(),
    };
    assert_eq!(
        env.context_after(None).unwrap(),
        "<environment_context>\n  <home>/A&amp;B</home>\n  <cwd>/&lt;project&gt;</cwd>\n</environment_context>"
    );
}
