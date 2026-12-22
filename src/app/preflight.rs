use super::Shiomi;
use crate::catalog::{CatalogReport, Catalogs};
use crate::error::Error;
use crate::tool::RegisteredTool;
use std::sync::Arc;

pub enum Progress {
    Configured(String),
    SystemReady,
    Catalog(CatalogReport),
}

pub struct Preflight;

impl Preflight {
    pub fn run(tools: Vec<RegisteredTool>, report: impl Fn(Progress) + Sync) -> Result<Shiomi, Error> {
        let mut app = Shiomi::configured(tools)?;
        report(Progress::Configured(app.name().to_owned()));
        crate::prompt::ensure_entry(app.home().unwrap(), app.name())?;
        report(Progress::SystemReady);
        let catalogs = Catalogs::load(&app, |result| report(Progress::Catalog(result)));
        // Workers have joined and the instance has not been shared with sessions yet.
        Arc::get_mut(&mut app.0).unwrap().catalogs = Some(catalogs);
        Ok(app)
    }
}
