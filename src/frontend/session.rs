use crate::frontend::policy::Policies;
use shiomi::error::Error;
use shiomi::flight::Pilot;
use shiomi::program::launch::Launch;
use shiomi::program::Program;
use shiomi::request::Message;
use shiomi::response::Response;
use shiomi::store::{Mismatch, Opened};

pub struct Session<F> {
    pub program: Program,
    pub read_only: Option<Mismatch>,
    pub policies: Policies,
    fly: F,
}

pub trait Fly: Send + Sync + 'static {
    fn fly<T: Pilot>(&self, program: &Program, directive: String, pilot: &T) -> Result<Launch, Error>;
}

impl<F: Fly> Session<F> {
    pub fn open(opened: Opened, fly: F) -> Self {
        let (program, read_only) = match opened {
            Opened::Live(program) => (program, None),
            Opened::ReadOnly(program, mismatch) => (program, Some(mismatch)),
        };

        Self {
            program,
            read_only,
            policies: Policies::default(),
            fly,
        }
    }
}
