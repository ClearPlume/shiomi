use shiomi::app::approval::Batch;
use shiomi::error::Error;
use shiomi::flight::{Craft, Pilot, response::Delta};
use shiomi::program::launch::Landing;
use shiomi::protocol::{Protocol, Serves};
use shiomi::provider::ModelFor;
use shiomi::request::Reasoning;
use shiomi::tool::Verdict;
use std::cell::RefCell;

#[derive(Default)]
struct Recorder(RefCell<Vec<Delta>>);

impl Pilot for Recorder {
    fn approve(&self, _: Batch) -> Result<Option<Vec<Verdict>>, Error> {
        Ok(None)
    }
    fn aborted(&self) -> bool {
        false
    }
    fn telemetry(&self, delta: Delta) {
        self.0.borrow_mut().push(delta);
    }
}

pub fn ask<P: Protocol, V: Serves<P> + shiomi::catalog::CatalogProvider, M: ModelFor<V>>(
    protocol: P,
    provider: fn(shiomi::provider::Credentials) -> V,
    model: M,
    reasoning: Reasoning,
    question: &str,
) -> Vec<Delta> {
    shiomi::load_env().unwrap();
    let home = shiomi::app::Shiomi::resolve_home(None).unwrap();
    let app = shiomi::app::Shiomi::open(home, vec![]).unwrap();
    let craft = Craft::new(protocol, app.provider(provider), model, reasoning, app);
    let program = shiomi::program::Program::new(craft.binding());
    let pilot = Recorder::default();
    let launch = craft.fly(&program, question.into(), craft.app().environment().unwrap(), &pilot).unwrap();
    if let Some((Landing::Failed(reason), _)) = &launch.landing {
        panic!("{reason}");
    }
    assert!(matches!(launch.landing, Some((Landing::Stop, _))));
    let events = pilot.0.into_inner();
    assert!(events.iter().any(|d| matches!(d,Delta::Text(text) if !text.is_empty())));
    events
}
