use crate::error::Error;
use crate::stream::{Chunk, Ending, Piece, StreamBody};

pub struct Response {
    stream: StreamBody,
    pending: std::vec::IntoIter<Delta>,
    stage: StreamStage,
    model: Option<String>,
    text: String,
    reasoning: String,
    stop: Option<Ending>,
}

pub enum Delta {
    Model(String),
    Reasoning(String),
    Text(String),
    Transition,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum StreamStage {
    Initial,
    Model,
    Reasoning,
    Text,
}

impl Response {
    pub fn new(stream: StreamBody) -> Self {
        Self {
            stream,
            pending: Vec::new().into_iter(),
            stage: StreamStage::Initial,
            model: None,
            text: String::new(),
            reasoning: String::new(),
            stop: None,
        }
    }
}

impl Iterator for Response {
    type Item = Result<Delta, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stop.is_some() {
            return None;
        }

        loop {
            if let Some(delta) = self.pending.next() {
                return Some(Ok(delta));
            }

            let Chunk { model, pieces, .. } = match self.stream.next() {
                None => {
                    self.stop = self.stream.stop.take();
                    return None;
                }
                Some(chunk) => match chunk {
                    Ok(chunk) => chunk,
                    Err(e) => {
                        self.stop = self.stream.stop.take();
                        return Some(Err(e));
                    }
                },
            };

            let mut deltas = Vec::new();

            if let (None, Some(model)) = (&self.model, model) {
                self.model = Some(model.clone());
                self.stage = StreamStage::Model;
                deltas.push(Delta::Model(model));
            }

            for piece in pieces {
                match &piece {
                    Piece::Reasoning(reasoning) => self.reasoning.push_str(reasoning),
                    Piece::Text(text) => self.text.push_str(text),
                }

                let stage = StreamStage::from(&piece);
                if self.stage != stage && self.stage != StreamStage::Initial {
                    deltas.push(Delta::Transition);
                }
                self.stage = stage;

                deltas.push(piece.into());
            }
            self.pending = deltas.into_iter();
        }
    }
}

impl From<Piece> for Delta {
    fn from(piece: Piece) -> Self {
        match piece {
            Piece::Reasoning(reasoning) => Delta::Reasoning(reasoning),
            Piece::Text(text) => Delta::Text(text),
        }
    }
}

impl From<&Piece> for StreamStage {
    fn from(piece: &Piece) -> Self {
        match piece {
            Piece::Reasoning(_) => StreamStage::Reasoning,
            Piece::Text(_) => StreamStage::Text,
        }
    }
}
