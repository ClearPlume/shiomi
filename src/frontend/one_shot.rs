use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::role::Role::*;
use shiomi::stream::StreamBody;
use std::io;
use std::io::Write;

pub struct OneShot<F>
where
    F: Fn(Vec<Message>) -> Result<StreamBody, Error> + Send + Sync + 'static,
{
    chat: F,
}

impl<F> OneShot<F>
where
    F: Fn(Vec<Message>) -> Result<StreamBody, Error> + Send + Sync + 'static,
{
    pub fn new(chat: F) -> Self {
        Self { chat }
    }

    pub fn run(self) -> Result<(), Error> {
        let question = io::read_to_string(io::stdin())?;
        let body = (self.chat)(vec![User.says(&question)])?;

        let mut meta_processed = false;
        let mut in_reasoning = false;

        for chunk in body {
            let chunk = chunk?;
            if !meta_processed {
                meta_processed = true;

                if chunk.reasoning.is_some() {
                    in_reasoning = true;
                }
                if let Some(model) = chunk.model {
                    println!("{}", model);
                }
            }

            if let Some(ref reasoning) = chunk.reasoning {
                print!("\x1b[90m{}\x1b[0m", reasoning);
            } else if let Some(text) = chunk.text {
                if !text.is_empty() {
                    if in_reasoning {
                        in_reasoning = false;
                        print!("\n\n")
                    }

                    println!("{}", text);
                }
            }

            io::stdout().flush()?;
        }
        println!();

        Ok(())
    }
}
