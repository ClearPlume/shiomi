use crate::error::Error;
use crate::protocol::{Chunk, Extracted, Protocol, StopReason};
use std::io::{BufRead, BufReader};
use ureq::BodyReader;

pub struct StreamBody<P: Protocol> {
    reader: BufReader<BodyReader<'static>>,
    cursor: P::Cursor,
    pub stop: Option<Ending>,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Ending {
    Reason(StopReason),
    Failed,
}

impl<P: Protocol> StreamBody<P> {
    pub fn new(reader: BufReader<BodyReader<'static>>) -> Self {
        StreamBody {
            reader,
            cursor: P::Cursor::default(),
            stop: None,
        }
    }
}

impl<P: Protocol> Iterator for StreamBody<P> {
    type Item = Result<Chunk, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_until(&|| false)
    }
}

impl<P: Protocol> StreamBody<P> {
    pub(crate) fn next_until(&mut self, aborted: &impl Fn() -> bool) -> Option<Result<Chunk, Error>> {
        if self.stop.is_some() {
            return None;
        }

        let line = &mut String::new();
        loop {
            if aborted() {
                return None;
            }
            line.clear();

            return match self.reader.read_line(line) {
                Ok(0) => {
                    self.stop = Some(Ending::Failed);
                    Some(Err(Error::Protocol("stream ended without a stop reason".into())))
                }
                Ok(_) => {
                    log::debug!("{}\n", line);
                    let line = line.trim();

                    if line.is_empty() {
                        continue;
                    }

                    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                        continue;
                    };

                    match P::extract(&mut self.cursor, data) {
                        Ok(Extracted::Chunk(chunk)) => Some(Ok(chunk)),
                        Ok(Extracted::Final(chunk, reason)) => {
                            self.stop = Some(Ending::Reason(reason));
                            Some(Ok(chunk))
                        }
                        Ok(Extracted::Skip) => continue,
                        Ok(Extracted::End(reason)) => {
                            self.stop = Some(Ending::Reason(reason));
                            None
                        }
                        Err(e) => {
                            self.stop = Some(Ending::Failed);
                            Some(Err(e))
                        }
                    }
                }
                Err(e) => {
                    self.stop = Some(Ending::Failed);
                    Some(Err(Error::IO(e)))
                }
            };
        }
    }
}
