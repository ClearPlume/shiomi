mod event;
mod hint;
mod render;

use crate::frontend::tui::hint::HintLevel;
use arboard::Clipboard;
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Stylize};
use ratatui::text::Text;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui_textarea::{TextArea, WrapMode};
use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::role::Role;
use shiomi::stream::{Chunk, StreamBody};
use std::fmt::Display;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

pub struct Tui<F>
where
    F: Fn(Vec<Message>) -> Result<StreamBody, Error> + Send + Sync + 'static,
{
    provider_name: &'static str,
    model_name: &'static str,
    agent_name: String,
    chat: Arc<F>,
    streaming: Option<Receiver<Result<Chunk, Error>>>,

    textarea: TextArea<'static>,
    clipboard: Clipboard,
    messages: Vec<Message>,
    messages_height: u16,
    offsets: Vec<u16>,

    mode: Mode,
    selected: usize,
    scroll_offset: u16,
    chat_area: Rect,
    error: Option<Error>,
    hint: Option<(String, HintLevel, Instant)>,
    running: bool,
}

enum Mode {
    Insert,
    Select,
    Edit(TextArea<'static>),
}

impl PartialEq for Mode {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mode::Insert => write!(f, "Insert"),
            Mode::Select => write!(f, "Select"),
            Mode::Edit(..) => write!(f, "Edit"),
        }
    }
}

impl<F> Tui<F>
where
    F: Fn(Vec<Message>) -> Result<StreamBody, Error> + Send + Sync + 'static,
{
    pub fn new(provider_name: &'static str, model_name: &'static str, agent_name: String, chat: F) -> Self {
        let mut textarea = styled_textarea();
        textarea.set_placeholder_text("Write a message...");

        let clipboard = Clipboard::new().expect("Failed to initialize clipboard");

        Self {
            provider_name,
            model_name,
            agent_name,
            chat: Arc::new(chat),
            streaming: None,

            textarea,
            clipboard,
            messages: Vec::new(),
            messages_height: 0,
            offsets: Vec::new(),

            mode: Mode::Insert,
            selected: 0,
            scroll_offset: 0,
            chat_area: Rect::default(),
            error: None,
            hint: None,
            running: true,
        }
    }

    pub fn run(mut self) -> Result<(), Error> {
        ratatui::run(|terminal| self.main_loop(terminal))?;
        Ok(())
    }

    fn main_loop(&mut self, terminal: &mut DefaultTerminal) -> Result<(), Error> {
        while self.running {
            terminal.draw(|frame| self.render(frame))?;
            self.events()?;
        }

        Ok(())
    }

    fn estimate_tokens(&self) -> usize {
        let (mut ascii_chars, mut non_ascii_chars) = (0usize, 0usize);

        for message in &self.messages {
            for c in message.content.chars() {
                if c.is_ascii() {
                    ascii_chars += 1;
                } else {
                    non_ascii_chars += 1;
                }
            }
        }
        ascii_chars / 4 + non_ascii_chars * 2 / 3
    }

    fn recalculate_offsets(&mut self) {
        self.offsets.clear();
        let mut line = 0u16;

        for message in &self.messages {
            self.offsets.push(line);
            let text = self.message_to_text(message);
            let h = Paragraph::new(text)
                .wrap(Wrap { trim: false })
                // 每行前面的『▎>』『▎ 』『  』
                .line_count(self.chat_area.width - 2) as u16;
            line += h;
        }
        self.messages_height = line;
    }

    fn message_to_text<'a>(&'a self, message: &'a Message) -> Text<'a> {
        let mut msg = vec![];
        match message.role {
            Role::System => {}
            Role::User => {
                msg.push(Line::from(vec![
                    "You".blue(),
                    " ".into(),
                    "/".into(),
                    " ".into(),
                    format!("{}", message.timestamp.format("%m-%d %H:%M")).cyan(),
                ]));
            }
            Role::Assistant => {
                msg.push(Line::from(vec![
                    self.agent_name.as_str().magenta(),
                    " ".into(),
                    "/".into(),
                    " ".into(),
                    format!("{}", message.timestamp.format("%m-%d %H:%M")).cyan(),
                ]));
            }
        }
        msg.extend(Text::from(message.content.as_str()).lines);
        // 最后一个消息时，可能是状态或者错误
        msg.push(Line::default());
        Text::from(msg)
    }
}

fn styled_textarea() -> TextArea<'static> {
    let mut textarea = TextArea::default();
    textarea.set_block(Block::new().borders(Borders::ALL));
    textarea.set_wrap_mode(WrapMode::Glyph);
    textarea
}
