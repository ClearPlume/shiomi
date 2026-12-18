use shiomi::error::Error;
use shiomi::flight::Pilot;
use shiomi::flight::response::Delta;
use shiomi::program::launch::Launch;
use shiomi::tool::{ToolCall, Verdict};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};

pub enum Event {
    Delta(Delta),
    Approval(Approval),
    Landed(Launch),
    Grounded(Error),
}

pub struct Approval {
    pub call: ToolCall,
    pub reply: Sender<Verdict>,
}

pub struct Relay {
    tx: Sender<Event>,
    gone: AtomicBool,
}

impl Pilot for Relay {
    fn approve(&self, call: &ToolCall) -> Option<Verdict> {
        let (reply, rx) = channel();
        self.tx.send(Event::Approval(Approval { call: call.clone(), reply })).ok()?;
        rx.recv().ok()
    }

    fn telemetry(&self, delta: Delta) {
        if self.tx.send(Event::Delta(delta)).is_err() {
            self.gone.store(true, Ordering::Relaxed)
        }
    }

    fn aborted(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}
