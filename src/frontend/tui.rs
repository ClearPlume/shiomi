mod event;
mod hint;
mod render;

use crate::frontend::tui::hint::HintLevel;
use arboard::Clipboard;
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Stylize};
use ratatui::text::{Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui_textarea::{TextArea, WrapMode};
use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::response::{Delta, Response};
use shiomi::role::Role;
use std::fmt::Display;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

pub struct Tui<F>
where
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
{
    provider_name: &'static str,
    model_name: &'static str,
    agent_name: String,
    chat: Arc<F>,
    streaming: Option<Receiver<Result<Delta, Error>>>,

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
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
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
        let mut line_height = 0u16;

        for (index, message) in self.messages.iter().enumerate() {
            self.offsets.push(line_height);
            let message_lines = self.message_to_lines(message, index == self.selected, index == self.messages.len() - 1);
            line_height += Paragraph::new(message_lines).wrap(Wrap { trim: false }).line_count(self.chat_area.width) as u16;
        }
        self.messages_height = line_height;
    }

    fn message_to_lines<'a>(&'a self, message: &'a Message, is_selected: bool, is_last: bool) -> Vec<Line<'a>> {
        // 初始化
        let mut lines = Vec::new();
        let label = match message.role {
            Role::System => return lines,
            Role::User => "You".blue(),
            Role::Assistant => self.agent_name.as_str().magenta(),
        };
        let timestamp = Span::from(message.timestamp.format("%m-%d %H:%M").to_string());

        // 对话头
        lines.push(Line::from(vec![
            if self.mode == Mode::Select && is_selected {
                "▎ ".light_blue()
            } else {
                "  ".light_blue()
            },
            label,
            " / ".into(),
            timestamp.cyan(),
        ]));

        // 正文
        let prefix = if self.mode == Mode::Select && is_selected {
            "▎>".light_blue()
        } else {
            "  ".light_blue()
        };
        if let Some(ref reasoning) = message.reasoning {
            lines.extend(prefixed(reasoning, vec![prefix.clone(), "| ".into()]).map(|line| line.dark_gray()));
            lines.push(Line::default());
        }
        lines.extend(prefixed(&message.content, vec![prefix]));

        // 消息结尾
        if is_last {
            if self.streaming.is_some() {
                lines.push(Line::from(format!("  {} is talking...", self.agent_name).gray()));
            } else if let Some(ref e) = self.error {
                lines.push(Line::from(format!("  ✗ {e}").red().bold()));
            }
        } else {
            lines.push(Line::default());
        }

        lines
    }
}

fn styled_textarea() -> TextArea<'static> {
    let mut textarea = TextArea::default();
    textarea.set_block(Block::new().borders(Borders::ALL));
    textarea.set_wrap_mode(WrapMode::Glyph);
    textarea
}

fn prefixed<'a>(text: &'a str, prefix: Vec<Span<'a>>) -> impl Iterator<Item = Line<'a>> {
    Text::from(text).lines.into_iter().map(move |line| {
        let mut spans = prefix.clone();
        spans.extend(line.spans);
        Line::from(spans)
    })
}
