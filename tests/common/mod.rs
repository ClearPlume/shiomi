use shiomi::app::approval::Batch;
use shiomi::catalog::{Catalog, CatalogProvider, Model};
use shiomi::engine::Engine;
use shiomi::error::Error;
use shiomi::flight::{Craft, Pilot, response::Delta};
use shiomi::program::launch::Landing;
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

pub fn ask<V: CatalogProvider>(
    engine: impl FnOnce(Model<V>) -> Engine,
    provider: fn(shiomi::provider::Credentials) -> V,
    model: &str,
    reasoning: Reasoning,
    question: &str,
) -> Vec<Delta> {
    shiomi::load_env().unwrap();
    let home = shiomi::app::Shiomi::resolve_home(None).unwrap();
    let app = shiomi::app::Shiomi::open(home, vec![]).unwrap();
    // Parallel tests for one provider must not compete for the instance cache.
    let dir = std::env::temp_dir().join(format!("shiomi-provider-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir(&dir).unwrap();
    let catalog = Catalog::load(&dir, app.provider(provider));
    std::fs::remove_dir_all(dir).unwrap();
    let model = catalog
        .resolve(model)
        .unwrap_or_else(|| panic!("{} missing {model}: {:?}", V::NAME, catalog.error()));
    let craft = Craft::new(engine(model), app);
    let program = shiomi::program::Program::new(craft.binding());
    let pilot = Recorder::default();
    let launch = craft
        .fly(&program, question.into(), craft.app().environment().unwrap(), reasoning, &pilot)
        .unwrap();
    if let Some((Landing::Failed(reason), _)) = &launch.landing {
        panic!("{reason}");
    }
    assert!(matches!(launch.landing, Some((Landing::Stop, _))));
    let events = pilot.0.into_inner();
    assert!(events.iter().any(|d| matches!(d,Delta::Text(text) if !text.is_empty())));
    events
}
