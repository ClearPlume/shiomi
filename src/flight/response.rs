use crate::error::Error;
use crate::program::content::{Content, Element};
use crate::program::launch::Burn;
use crate::protocol::stream::{Ending, StreamBody};
use crate::protocol::{Chunk, Piece, PieceKind, Protocol};
use crate::tool::{ToolCall, ToolResult};
use std::collections::BTreeMap;
use std::vec;

pub struct Response<P: Protocol> {
    stream: StreamBody<P>,
    pending: vec::IntoIter<Delta>,
    model: Option<String>,
    pieces: Vec<Piece>,
    identities: BTreeMap<usize, String>,
    stop: Option<Ending>,
}

pub enum Delta {
    Model(String),
    Reasoning(String),
    Text(String),
    ToolCall { index: usize, call: ToolCall },
    Arguments { index: usize, fragment: String },
    Prepared { identity: String, description: String },
    Started { identity: String, position: usize, total: usize },
    Finished(ToolResult),
}

impl<P: Protocol> Response<P> {
    pub fn new(stream: StreamBody<P>) -> Self {
        Self {
            stream,
            pending: Vec::new().into_iter(),
            model: None,
            pieces: Vec::new(),
            identities: BTreeMap::new(),
            stop: None,
        }
    }

    pub fn finish(mut self) -> Result<Burn, Error> {
        let stop = match self.stop {
            Some(Ending::Reason(reason)) => reason,
            Some(Ending::Failed) => return Err(Error::Protocol("cannot finish a failed response".into())),
            None => return Err(Error::Protocol("response has not ended".into())),
        };
        let mut groups = BTreeMap::new();
        for Piece { index, kind } in self.pieces {
            groups.entry(index).or_insert_with(Vec::new).push(kind);
        }
        let output = groups
            .into_iter()
            .map(|(index, pieces)| assemble(index, pieces, self.identities.remove(&index)))
            .collect::<Result<_, _>>()?;
        Ok(Burn {
            served: self.model,
            output,
            stop,
            results: Vec::new(),
        })
    }
}

fn assemble(index: usize, pieces: Vec<PieceKind>, identity: Option<String>) -> Result<Element, Error> {
    let mut identity = identity;
    let mut content = None;
    let mut echo = None;
    for piece in pieces {
        match (&mut content, piece) {
            (_, PieceKind::Echo(value)) if echo.is_none() => echo = Some(value),
            (None, PieceKind::Reasoning(text)) => content = Some(Content::Reasoning(text)),
            (None, PieceKind::Text(text)) => content = Some(Content::Text(text)),
            (Some(Content::Reasoning(buf)), PieceKind::Reasoning(text)) | (Some(Content::Text(buf)), PieceKind::Text(text)) => {
                buf.push_str(&text)
            }
            (None, PieceKind::ToolCallStart { id, name }) => {
                content = Some(Content::ToolCall(ToolCall {
                    identity: identity.take().expect("tool start assigned identity"),
                    id,
                    name,
                    description: None,
                    arguments: String::new(),
                }));
            }
            (Some(Content::ToolCall(call)), PieceKind::ToolCallDelta(param)) => call.arguments.push_str(&param),
            _ => return Err(Error::Protocol(format!("unexpected piece for output index {index}"))),
        }
    }
    let content = content.ok_or_else(|| Error::Protocol(format!("missing content for output index {index}")))?;
    Ok(Element { content, echo })
}

impl<P: Protocol> Iterator for Response<P> {
    type Item = Result<Delta, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_until(&|| false)
    }
}

impl<P: Protocol> Response<P> {
    pub(crate) fn next_until(&mut self, aborted: &impl Fn() -> bool) -> Option<Result<Delta, Error>> {
        if self.stop.is_some() {
            return None;
        }

        loop {
            if aborted() {
                return None;
            }
            if let Some(delta) = self.pending.next() {
                return Some(Ok(delta));
            }

            let Chunk { model, pieces } = match self.stream.next_until(aborted) {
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
                if let Some(delta) = display_delta::<P>(piece.index, &piece.kind) {
                    if let Delta::ToolCall { call, .. } = &delta {
                        self.identities.insert(piece.index, call.identity.clone());
                    }
                    deltas.push(delta);
                }
                self.pieces.push(piece);
            }
            self.pending = deltas.into_iter();
        }
    }
}

fn display_delta<P: Protocol>(index: usize, kind: &PieceKind) -> Option<Delta> {
    match kind {
        PieceKind::Reasoning(reasoning) if reasoning.is_empty() => None,
        PieceKind::Reasoning(reasoning) => Some(Delta::Reasoning(reasoning.clone())),
        PieceKind::Text(text) => Some(Delta::Text(text.clone())),
        PieceKind::ToolCallStart { id, name } => Some(Delta::ToolCall {
            index,
            call: ToolCall {
                identity: P::tool_identify(id.as_ref(), name),
                id: id.clone(),
                name: name.clone(),
                arguments: String::new(),
                description: None,
            },
        }),
        PieceKind::ToolCallDelta(fragment) => Some(Delta::Arguments {
            index,
            fragment: fragment.clone(),
        }),
        PieceKind::Echo(_) => None,
    }
}
