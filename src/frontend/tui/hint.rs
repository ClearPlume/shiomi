use crate::frontend::tui::Tui;
use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::response::Response;
use std::time::Instant;

impl<F> Tui<F>
where
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
{
    pub fn hint(&mut self, message: impl ToString, level: HintLevel) {
        self.hint = Some((message.to_string(), level, Instant::now()));
    }
}

#[allow(unused)]
pub enum HintLevel {
    Info,
    Warn,
    Error,
}
