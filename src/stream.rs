use crate::error::Error;
use crate::role::Role;
use std::io::{BufRead, BufReader};
use ureq::BodyReader;

pub struct StreamBody {
    pub reader: BufReader<BodyReader<'static>>,
    pub chunk_extractor: fn(&str) -> Result<Extracted, Error>,
    pub stop: Option<Ending>,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Extracted {
    Chunk(Chunk),
    Skip,
    End(StopReason),
}

#[derive(PartialEq, Eq, Debug)]
pub enum Ending {
    Reason(StopReason),
    Failed,
}

#[derive(PartialEq, Eq, Debug)]
pub enum StopReason {
    Stop,
    Length,
    ContentFilter,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Chunk {
    pub model: Option<String>,
    pub role: Option<Role>,
    pub pieces: Vec<Piece>,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Piece {
    Reasoning(String),
    Text(String),
}

impl StreamBody {
    pub fn new(reader: BufReader<BodyReader<'static>>, chunk_extractor: fn(&str) -> Result<Extracted, Error>) -> Self {
        StreamBody {
            reader,
            chunk_extractor,
            stop: None,
        }
    }
}

impl Iterator for StreamBody {
    type Item = Result<Chunk, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stop.is_some() {
            return None;
        }

        let line = &mut String::new();
        loop {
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

                    match (self.chunk_extractor)(data) {
                        Ok(Extracted::Chunk(chunk)) => Some(Ok(chunk)),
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
