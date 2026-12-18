pub mod response;

use crate::error::Error;
use crate::flight::response::{Delta, Response};
use crate::program::content::Content;
use crate::program::launch::{Burn, Landing, Launch};
use crate::program::{Binding, Program};
use crate::protocol::stream::{Ending, StreamBody};
use crate::protocol::{Protocol, Serves, StopReason, json};
use crate::provider::ModelFor;
use crate::request::Reasoning;
use crate::tool::{Outcome, Tool, ToolCall, ToolResult, ToolSpec, Verdict};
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
    tools: Vec<Tool>,
}

impl<P: Protocol, V: Serves<P>, M: ModelFor<V>> Craft<P, V, M> {
    pub fn new(protocol: P, provider: V, model: M, reasoning: Reasoning, tools: Vec<Tool>) -> Self {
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

        let mut launch = Launch {
            model: model_name.to_string(),
            directive,
            launched: Local::now(),
            trajectory: Vec::new(),
            landing: None,
        };

        let landing = loop {
            if pilot.aborted() {
                break Some(Landing::Aborted);
            }

            let mut response = match self.burn(program, &launch, model_name, &url, &headers) {
                Ok(response) => response,
                Err(e) => break Some(Landing::Failed(e.to_string())),
            };

            let read_error = 'read: {
                for delta in &mut response {
                    if pilot.aborted() {
                        break 'read Some(Landing::Aborted);
                    }

                    let delta = match delta {
                        Ok(delta) => delta,
                        Err(e) => break 'read Some(Landing::Failed(e.to_string())),
                    };

                    pilot.telemetry(delta);
                }
                None
            };

            if read_error.is_some() {
                break read_error;
            }

            let stop = response.stop.take();
            let (served, output) = response.finish();
            let results = output
                .iter()
                .filter_map(|element| match &element.content {
                    Content::ToolCall(call) => Some(call),
                    _ => None,
                })
                .map(|call| {
                    let verdict = pilot.approve(call);

                    ToolResult::new(call.clone(), Outcome::Aborted)
                })
                .collect();

            launch.trajectory.push(Burn { served, output, results });

            if let Some(stop) = stop {
                if matches!(stop, Ending::Reason(StopReason::Stop)) {
                    break Some(Landing::Stop);
                }
            }
        };

        if let Some(landing) = landing {
            launch.landing = Some((landing, Local::now()))
        } else {
            launch.landing = Some((Landing::Stop, Local::now()));
        }

        Ok(launch)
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

    fn execute(&self, call: &ToolCall, verdict: Verdict) -> Outcome {
        todo!()
    }
}
