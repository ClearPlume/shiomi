pub mod response;

use crate::error::Error;
use crate::flight::response::{Delta, Response};
use crate::program::content::Content;
use crate::program::launch::{Landing, Launch};
use crate::program::{Binding, Program};
use crate::protocol::stream::StreamBody;
use crate::protocol::{Protocol, Serves, StopReason, json};
use crate::provider::ModelFor;
use crate::request::Reasoning;
use crate::tool::{Outcome, RegisteredTool, ToolCall, ToolResult, ToolSpec, Verdict};
use chrono::Local;
use std::io::BufReader;
use std::iter::once;
use ureq::http::HeaderValue;

pub trait Pilot {
    fn approve(&self, call: &ToolCall) -> Option<Verdict>;
    fn telemetry(&self, delta: Delta);
    fn aborted(&self) -> bool;
}

pub struct Craft<P, V, M> {
    protocol: P,
    provider: V,
    model: M,
    reasoning: Reasoning,
    tools: Vec<RegisteredTool>,
}

impl<P: Protocol, V: Serves<P>, M: ModelFor<V>> Craft<P, V, M> {
    pub fn new(protocol: P, provider: V, model: M, reasoning: Reasoning, tools: Vec<RegisteredTool>) -> Self {
        Self {
            provider,
            model,
            reasoning,
            tools,
            protocol,
        }
    }

    pub fn binding(&self) -> Binding {
        Binding {
            provider: V::NAME.to_string(),
            protocol: P::NAME.to_string(),
            model: self.model.name().to_string(),
            tools: self.tools.iter().map(|tool| tool.spec.clone()).collect(),
        }
    }

    pub fn tools(&self) -> Vec<&ToolSpec> {
        self.tools.iter().map(|tool| &tool.spec).collect()
    }

    pub fn fly(&self, program: &Program, directive: String, pilot: &impl Pilot) -> Result<Launch, Error> {
        let model_name = self.model.name();
        let url = V::url(model_name);
        let key = self.provider.key()?;
        let headers = V::headers(key);

        let launch = Launch {
            model: model_name.to_string(),
            directive,
            launched: Local::now(),
            trajectory: Vec::new(),
            landing: None,
        };

        if pilot.aborted() {
            return Ok(launch.land(Landing::Aborted));
        }
        let response = self.burn(program, &launch, model_name, &url, &headers);
        receive(launch, response, pilot)
    }

    fn burn(
        &self,
        program: &Program,
        launch: &Launch,
        model_name: &str,
        url: &str,
        headers: &[(&'static str, HeaderValue)],
    ) -> Result<Response<P>, Error> {
        log::trace!("{headers:?}");

        let Program {
            briefing, binding, launches, ..
        } = program;

        let reasoning = V::reasoning(self.reasoning);
        let request = P::request(model_name, reasoning, briefing, &binding.tools, launches.iter().chain(once(launch)));

        log::debug!("request sent: {} with {}", V::NAME, model_name);

        let body = json::to_string(&request)?;
        log::trace!("{body}");

        let mut req = ureq::post(url).config().http_status_as_error(false).build();

        for (key, value) in headers {
            req = req.header(*key, value);
        }

        let response = req.header("content-type", "application/json").send(body)?;

        let status = response.status();
        if !status.is_success() {
            let body = response.into_body().read_to_string()?;
            return Err(Error::Api {
                status: status.as_u16(),
                body,
            });
        }

        log::debug!("response: {}", status);
        log::trace!("{:#?}", response.headers());
        log::trace!("{:#?}", response.body());

        Ok(Response::new(StreamBody::new(BufReader::new(response.into_body().into_reader()))))
    }
}

// Only text turns can run to completion until tool execution is connected.
fn receive<P: Protocol>(mut launch: Launch, response: Result<Response<P>, Error>, pilot: &impl Pilot) -> Result<Launch, Error> {
    let mut response = match response {
        Ok(response) => response,
        Err(error) => return launch.fail(error),
    };
    loop {
        if pilot.aborted() {
            return Ok(launch.land(Landing::Aborted));
        }
        let delta = response.next();
        if pilot.aborted() {
            return Ok(launch.land(Landing::Aborted));
        }
        match delta {
            Some(Ok(delta)) => pilot.telemetry(delta),
            Some(Err(error)) => return launch.fail(error),
            None => break,
        }
    }

    let mut burn = match response.finish() {
        Ok(burn) => burn,
        Err(error) => return launch.fail(error),
    };
    let stop = burn.stop;
    if stop == StopReason::Length {
        for element in &burn.output {
            let Content::ToolCall(call) = &element.content else {
                continue;
            };
            if serde_json::from_str::<serde::de::IgnoredAny>(&call.arguments).is_err_and(|error| error.is_eof()) {
                burn.results.push(ToolResult::new(call, Outcome::IncompleteArguments));
            }
        }
    }
    launch.trajectory.push(burn);
    let landing = match stop {
        StopReason::Length => Landing::Length,
        StopReason::ContentFilter => Landing::ContentFilter,
        StopReason::Stop if launch.pending_calls().next().is_some() => Landing::Failed("tool execution is not implemented".into()),
        StopReason::Stop => Landing::Stop,
    };
    Ok(launch.land(landing))
}

#[cfg(test)]
mod tests;
