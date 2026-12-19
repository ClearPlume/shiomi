use crate::frontend::session::Fly;
use crate::frontend::tui::Tui;
use std::time::Instant;

impl<F: Fly> Tui<F> {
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
