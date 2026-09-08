use crate::error::Error;
use std::io::{BufRead, BufReader};
use ureq::BodyReader;

pub struct StreamBody {
    pub reader: BufReader<BodyReader<'static>>,
    pub chunk_exactor: fn(&str) -> Result<Extracted, Error>,
}

pub enum Extracted {
    Chunk(Chunk),
    Skip,
    End,
}

pub struct Chunk {
    pub model: Option<String>,
    pub pieces: Vec<Piece>,
}

pub enum Piece {
    Reasoning(String),
    Text(String),
}

impl StreamBody {
    pub fn new(reader: BufReader<BodyReader<'static>>, chunk_exactor: fn(&str) -> Result<Extracted, Error>) -> Self {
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
                Ok(0) => None,
                Ok(_) => {
                    log::debug!("{}\n", line);
                    let line = line.trim();

                    if line.is_empty() {
                        continue;
                    }

                    let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                        continue;
                    };

                    match (self.chunk_exactor)(data) {
                        Ok(Extracted::Chunk(chunk)) => Some(Ok(chunk)),
                        Ok(Extracted::Skip) => continue,
                        Ok(Extracted::End) => None,
                        Err(e) => Some(Err(e)),
                    }
                }
                Err(e) => Some(Err(Error::IO(e))),
            };
        }
    }
}
