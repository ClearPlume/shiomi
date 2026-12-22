pub mod response;
use crate::app::{
    Shiomi,
    approval::{Batch, Review},
};

use crate::error::Error;
use crate::flight::response::{Delta, Response};
use crate::program::content::Content;
use crate::program::launch::Environment;
use crate::program::launch::{Burn, Landing, Launch};
use crate::program::{Binding, Program};
use crate::protocol::stream::StreamBody;
use crate::protocol::{Protocol, Serves, StopReason, json};
use crate::provider::ModelFor;
use crate::request::Reasoning;
use crate::tool::{Outcome, ToolResult, Verdict};
use chrono::Local;
use std::io::BufReader;
use std::iter::once;
use ureq::http::HeaderValue;

pub trait Pilot {
    fn approve(&self, batch: Batch) -> Result<Option<Vec<Verdict>>, Error>;
    fn telemetry(&self, delta: Delta);
    fn aborted(&self) -> bool;
}

pub struct Craft<P, V, M> {
    _protocol: P,
    provider: V,
    model: M,
    reasoning: Reasoning,
    app: Shiomi,
}

impl<P: Protocol, V: Serves<P>, M: ModelFor<V>> Craft<P, V, M> {
    pub fn new(protocol: P, provider: V, model: M, reasoning: Reasoning, app: Shiomi) -> Self {
        Self {
            provider,
            model,
            reasoning,
            app,
            _protocol: protocol,
        }
    }

    pub fn app(&self) -> &Shiomi {
        &self.app
    }

    pub fn binding(&self) -> Binding {
        Binding {
            provider: V::NAME.to_string(),
            protocol: P::NAME.to_string(),
            model: self.model.name().to_string(),
        }
    }

    pub fn fly(&self, program: &Program, directive: String, environment: Environment, pilot: &impl Pilot) -> Result<Launch, Error> {
        let _active = self.app.running();
        let model_name = self.model.name();
        let url = V::url(model_name);
        let key = self.provider.key()?;
        let headers = V::headers(key);

        let launch = Launch {
            environment,
            model: model_name.to_string(),
            directive,
            launched: Local::now(),
            trajectory: Vec::new(),
            landing: None,
        };

        let briefing = match self.app.briefing() {
            Ok(briefing) => briefing,
            Err(error) => return launch.fail(error),
        };
        run_launch(&self.app, launch, pilot, |turn| self.burn(program, turn, &briefing, &url, &headers))
    }

    fn burn(
        &self,
        program: &Program,
        launch: &Launch,
        briefing: &str,
        url: &str,
        headers: &[(&'static str, HeaderValue)],
    ) -> Result<Response<P>, Error> {
        log::trace!("{headers:?}");

        let model_name = launch.model.as_str();

        let reasoning = V::reasoning(self.reasoning);
        let request = P::request(
            model_name,
            reasoning,
            briefing,
            &self.app.specs(),
            program.launches.iter().chain(once(launch)),
        );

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

pub const MAX_BURNS: usize = 20;

fn run_launch<P: Protocol>(
    app: &Shiomi,
    mut launch: Launch,
    pilot: &impl Pilot,
    mut request: impl FnMut(&Launch) -> Result<Response<P>, Error>,
) -> Result<Launch, Error> {
    loop {
        if pilot.aborted() {
            return Ok(launch.land(Landing::Aborted));
        }
        if launch.trajectory.len() >= MAX_BURNS {
            return Ok(launch.land(Landing::Length));
        }
        let response = request(&launch).and_then(|response| receive(response, pilot));
        if pilot.aborted() {
            return Ok(launch.land(Landing::Aborted));
        }
        let mut burn = match response {
            Ok(burn) => burn,
            Err(e) => return launch.fail(e),
        };
        let decision = resolve_batch(app, &launch.environment.cwd, &mut burn, pilot);
        let stop = burn.stop;
        let calls = !burn.results.is_empty();
        launch.trajectory.push(burn);
        match decision {
            Err(error) => return launch.fail(error),
            Ok(false) => return Ok(launch.land(Landing::Aborted)),
            Ok(true) if calls => continue,
            Ok(true) => {
                return Ok(launch.land(match stop {
                    StopReason::Length => Landing::Length,
                    StopReason::ContentFilter => Landing::ContentFilter,
                    StopReason::Stop => Landing::Stop,
                }));
            }
        }
    }
}

fn receive<P: Protocol>(mut response: Response<P>, pilot: &impl Pilot) -> Result<Burn, Error> {
    while let Some(delta) = response.next_until(&|| pilot.aborted()) {
        if pilot.aborted() {
            break;
        }
        pilot.telemetry(delta?);
    }
    response.finish()
}

// Prepared closures borrow the registry and stay on this thread. Only the review crosses the channel.
fn resolve_batch(app: &Shiomi, cwd: &std::path::Path, burn: &mut Burn, pilot: &impl Pilot) -> Result<bool, Error> {
    let mut prepared = Vec::new();
    let mut items = Vec::new();
    for element in &mut burn.output {
        let Content::ToolCall(call) = &mut element.content else { continue };
        let result =
            if burn.stop == StopReason::Length && serde_json::from_str::<serde::de::IgnoredAny>(&call.arguments).is_err_and(|e| e.is_eof()) {
                Err(Outcome::IncompleteArguments)
            } else {
                app.enabled(&call.name)
                    .ok_or(Outcome::Unresolved)
                    .and_then(|tool| tool.prepare(&call.arguments))
            };
        if let Ok(ready) = &result {
            call.description = Some(ready.description.clone());
            pilot.telemetry(Delta::Prepared {
                identity: call.identity.clone(),
                description: ready.description.clone(),
            });
        } else if let Err(reason) = &result {
            pilot.telemetry(Delta::Finished(ToolResult::new(call, reason.clone())));
        }
        items.push(Review {
            call: call.clone(),
            failure: result.as_ref().err().cloned(),
            choice: None,
        });
        prepared.push((call, result));
    }
    let count = prepared.iter().filter(|(_, r)| r.is_ok()).count();
    let decision = if count == 0 {
        Ok(Some(vec![]))
    } else if pilot.aborted() {
        Ok(None)
    } else {
        pilot.approve(Batch::new(app.clone(), items))
    }
    .and_then(|reply| match reply {
        Some(v) if v.len() != count => Err(Error::Session("审批结果数量不匹配".into())),
        other => Ok(other),
    });
    let (mut verdicts, status) = match decision {
        Ok(Some(v)) => (v.into_iter(), Ok(true)),
        Ok(None) => (vec![].into_iter(), Ok(false)),
        Err(e) => (vec![].into_iter(), Err(e)),
    };
    // Publish refusals before a slow earlier call can block the worker. Reserve
    // each approved result in output order, defaulting to Aborted until started.
    let mut approved = Vec::new();
    for (call, ready) in prepared {
        let outcome = match ready {
            Err(reason) => reason,
            Ok(ready) => match verdicts.next() {
                Some(Verdict::Allow(grant)) => {
                    approved.push((burn.results.len(), ready, grant));
                    Outcome::Aborted
                }
                Some(Verdict::Deny(note)) => {
                    let outcome = Outcome::Denied(note);
                    pilot.telemetry(Delta::Finished(ToolResult::new(call, outcome.clone())));
                    outcome
                }
                None => {
                    pilot.telemetry(Delta::Finished(ToolResult::new(call, Outcome::Aborted)));
                    Outcome::Aborted
                }
            },
        };
        burn.results.push(ToolResult::new(call, outcome));
    }
    let total = approved.len();
    for (i, (slot, ready, grant)) in approved.into_iter().enumerate() {
        let result = &mut burn.results[slot];
        if !pilot.aborted() {
            pilot.telemetry(Delta::Started {
                identity: result.identity.clone(),
                position: i + 1,
                total,
            });
            (result.outcome, result.description) = ready.resolve(cwd, Verdict::Allow(grant));
        }
        pilot.telemetry(Delta::Finished(result.clone()));
    }
    status
}

#[cfg(test)]
mod tests;
