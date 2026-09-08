use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::response::{Delta, Response};
use shiomi::role::Role::*;
use std::io;
use std::io::Write;

pub struct OneShot<F>
where
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
{
    chat: F,
}

impl<F> OneShot<F>
where
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
{
    pub fn new(chat: F) -> Self {
        Self { chat }
    }

    pub fn run(self) -> Result<(), Error> {
        let question = io::read_to_string(io::stdin())?;
        let body = (self.chat)(vec![User.says(&question)])?;

        for delta in body {
            let delta = delta?;
            match delta {
                Delta::Model(_) => {}
                Delta::Reasoning(reasoning) => print!("\x1b[90m{}\x1b[0m", reasoning),
                Delta::Text(text) => print!("{}", text),
                Delta::Transition => print!("\n\n"),
            }
            io::stdout().flush()?;
        }

        println!();
        Ok(())
    }
}
