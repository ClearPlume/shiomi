use crate::error::Error;
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use ureq::BodyReader;

#[derive(Deserialize)]
pub struct Chunk {
    pub model: String,
    pub text: String,
    pub reasoning: Option<String>,
}

pub struct StreamBody {
    pub reader: BufReader<BodyReader<'static>>,
    pub chunk_exactor: fn(&str) -> Result<Option<Chunk>, Error>,
}

impl StreamBody {
    pub fn new(reader: BufReader<BodyReader<'static>>, chunk_exactor: fn(&str) -> Result<Option<Chunk>, Error>) -> Self {
        StreamBody { reader, chunk_exactor }
    }
}

impl Iterator for StreamBody {
    type Item = Result<Chunk, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let line = &mut String::new();
        loop {
            line.clear();

            return match self.reader.read_line(line) {
                Ok(0) => Some(Err(Error::Protocol("stream ended without [DONE]".to_string()))),
                Ok(_) => {
                    log::debug!("{}\n", line);
                    let line = line.trim();

                    if line.is_empty() {
                        continue;
                    }

                    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                        continue;
                    };

                    if data == "[DONE]" {
                        return None;
                    }

                    match (self.chunk_exactor)(data) {
                        Ok(Some(chunk)) => Some(Ok(chunk)),
                        Ok(None) => continue,
                        Err(e) => Some(Err(e)),
                    }
                }
                Err(e) => Some(Err(Error::IO(e))),
            };
        }
    }
}
