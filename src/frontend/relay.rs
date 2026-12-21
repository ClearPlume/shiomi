use shiomi::app::approval::Batch;
use shiomi::error::Error;
use shiomi::flight::Pilot;
use shiomi::flight::response::Delta;
use shiomi::program::launch::Launch;
use shiomi::tool::Verdict;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Event {
    Delta(Delta),
    Approval(Approval),
    Landed(Launch),
    Grounded(Error),
}

pub struct Approval {
    pub batch: Batch,
    pub reply: Sender<Result<Option<Vec<Verdict>>, Error>>,
}

pub struct Relay {
    tx: Sender<Event>,
    gone: Arc<AtomicBool>,
}

pub struct Flight {
    pub events: Receiver<Event>,
    gone: Arc<AtomicBool>,
}

impl Flight {
    pub fn aborted(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
    pub fn abort(&self) {
        self.gone.store(true, Ordering::Relaxed);
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.abort();
    }
}

impl Relay {
    pub fn channel() -> (Self, Flight) {
        let (tx, events) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        (Self { tx, gone: gone.clone() }, Flight { events, gone })
    }

    pub fn finish(self, result: Result<Launch, Error>) {
        let _ = self.tx.send(match result {
            Ok(launch) => Event::Landed(launch),
            Err(error) => Event::Grounded(error),
        });
    }
}

impl Pilot for Relay {
    fn approve(&self, batch: Batch) -> Result<Option<Vec<Verdict>>, Error> {
        let (reply, rx) = channel();
        if self.tx.send(Event::Approval(Approval { batch, reply })).is_err() {
            return Ok(None);
        }
        rx.recv().unwrap_or(Ok(None))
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
