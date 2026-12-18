use crate::error::Error;
use crate::program::content::{Content, Element};
use crate::protocol::stream::{Ending, StreamBody};
use crate::protocol::{Chunk, Piece, PieceKind, Protocol};
use crate::tool::ToolCall;
use std::collections::BTreeMap;
use std::vec;

pub struct Response<P: Protocol> {
    stream: StreamBody<P>,
    pending: vec::IntoIter<Delta>,
    model: Option<String>,
    pieces: Vec<Piece>,
    pub stop: Option<Ending>,
}

pub enum Delta {
    Model(String),
    Reasoning(String),
    Text(String),
    ToolCall { id: Option<String>, name: String },
}

impl<P: Protocol> Response<P> {
    pub fn new(stream: StreamBody<P>) -> Self {
        Self {
            stream,
            pending: Vec::new().into_iter(),
            model: None,
            pieces: Vec::new(),
            stop: None,
        }
    }

    pub fn finish(self) -> (Option<String>, Vec<Element>) {
        let mut groups = BTreeMap::new();

        for Piece { index, kind } in self.pieces {
            groups.entry(index).or_insert(Vec::new()).push(kind);
        }

        let output = groups
            .into_values()
            .into_iter()
            .map(|group| {
                let mut content = None;
                let mut echo = None;

                for piece in group {
                    match piece {
                        PieceKind::Reasoning(reasoning) => {
                            if let Some(Content::Reasoning(ref mut r)) = content {
                                r.push_str(reasoning.as_str());
                            } else {
                                content = Some(Content::Reasoning(reasoning));
                            }
                        }
                        PieceKind::Text(text) => {
                            if let Some(Content::Text(ref mut t)) = content {
                                t.push_str(text.as_str());
                            } else {
                                content = Some(Content::Text(text));
                            }
                        }
                        PieceKind::ToolCallStart { id, name } => {
                            content = Some(Content::ToolCall(ToolCall {
                                identity: P::tool_identify(id.as_ref(), &name),
                                id,
                                name,
                                arguments: String::new(),
                            }));
                        }
                        PieceKind::ToolCallDelta(param) => {
                            let Some(Content::ToolCall(ref mut call)) = content else {
                                unreachable!(r"¯\_(ツ)_/¯");
                            };

                            call.arguments.push_str(&param);
                        }
                        PieceKind::Echo(e) => echo = Some(e),
                    }
                }

                Element {
                    content: content.expect(r"¯\_(ツ)_/¯"),
                    echo,
                }
            })
            .collect();
        (self.model, output)
    }
}

impl<P: Protocol> Iterator for Response<P> {
    type Item = Result<Delta, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stop.is_some() {
            return None;
        }

        loop {
            if let Some(delta) = self.pending.next() {
                return Some(Ok(delta));
            }

            let Chunk { model, pieces } = match self.stream.next() {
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
                deltas.push(Delta::Model(model));
            }

            for piece in pieces {
                if let Some(delta) = display_delta(&piece.kind) {
                    deltas.push(delta);
                }
                self.pieces.push(piece);
            }
            self.pending = deltas.into_iter();
        }
    }
}

fn display_delta(kind: &PieceKind) -> Option<Delta> {
    match kind {
        PieceKind::Reasoning(reasoning) => Some(Delta::Reasoning(reasoning.clone())),
        PieceKind::Text(text) => Some(Delta::Text(text.clone())),
        PieceKind::ToolCallStart { id, name } => Some(Delta::ToolCall {
            id: id.clone(),
            name: name.clone(),
        }),
        PieceKind::ToolCallDelta(_) => None,
        PieceKind::Echo(_) => None,
    }
}
