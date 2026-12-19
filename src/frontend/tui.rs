mod event;
mod hint;
mod render;

use super::session::{Fly, Session};
use crate::frontend::tui::hint::HintLevel;
use arboard::Clipboard;
use chrono::{DateTime, Local};
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Stylize};
use ratatui::text::{Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui_textarea::{TextArea, WrapMode};
use shiomi::error::Error;
use shiomi::flight::response::Delta;
use shiomi::program::{content::Content, launch::Landing};
use std::fmt::Display;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Directive(usize),
    Text(usize, usize, usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    User,
    Text,
    Reasoning,
    Tool,
    Status,
    Failure,
}

struct Row {
    kind: Kind,
    target: Option<Target>,
    content: String,
    timestamp: DateTime<Local>,
}

pub struct Tui<F> {
    agent_name: String,
    session: Session<F>,
    textarea: TextArea<'static>,
    clipboard: Option<Clipboard>,
    messages: Vec<Row>,
    messages_height: u16,
    offsets: Vec<u16>,

    mode: Mode,
    selected: usize,
    scroll_offset: u16,
    chat_area: Rect,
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

impl<F: Fly> Tui<F> {
    pub fn new(session: Session<F>, agent_name: String) -> Self {
        let mut textarea = styled_textarea();
        textarea.set_placeholder_text("Write a message...");
        let mut tui = Self {
            session,
            agent_name,
            textarea,
            clipboard: None,
            messages: Vec::new(),
            messages_height: 0,
            offsets: Vec::new(),

            mode: Mode::Insert,
            selected: 0,
            scroll_offset: 0,
            chat_area: Rect::default(),
            hint: None,
            running: true,
        };
        tui.rebuild();
        tui
    }

    // Rows are disposable. Only the landed trajectory supplies editable addresses.
    fn rebuild(&mut self) {
        self.messages.clear();
        for (turn, launch) in self.session.program().launches.iter().enumerate() {
            let timestamp = launch.launched;
            self.messages.push(Row {
                kind: Kind::User,
                target: Some(Target::Directive(turn)),
                content: launch.directive.clone(),
                timestamp,
            });
            let timestamp = launch.landing.as_ref().map_or(timestamp, |(_, at)| *at);
            for (b, burn) in launch.trajectory.iter().enumerate() {
                for (i, element) in burn.output.iter().enumerate() {
                    let (kind, target, content) = match &element.content {
                        Content::Text(text) => (Kind::Text, Some(Target::Text(turn, b, i)), text.clone()),
                        Content::Reasoning(text) => (Kind::Reasoning, None, text.clone()),
                        Content::ToolCall(call) => (Kind::Tool, None, call.name.clone()),
                    };
                    self.messages.push(Row {
                        kind,
                        target,
                        content,
                        timestamp,
                    });
                }
            }
            if let Some((landing, _)) = &launch.landing {
                let (kind, content) = match landing {
                    Landing::Stop => continue,
                    Landing::Length => (Kind::Status, "达到长度限制".into()),
                    Landing::ContentFilter => (Kind::Status, "内容被过滤".into()),
                    Landing::Aborted => (Kind::Status, "响应已中止".into()),
                    Landing::Failed(reason) => (Kind::Failure, format!("✗ {reason}")),
                };
                self.messages.push(Row {
                    kind,
                    target: None,
                    content,
                    timestamp,
                });
            }
        }
        self.selected = self.messages.len().saturating_sub(1);
    }

    fn preview(&mut self, delta: Delta) {
        let (kind, content) = match delta {
            Delta::Model(_) => return,
            Delta::Reasoning(s) => (Kind::Reasoning, s),
            Delta::Text(s) => (Kind::Text, s),
            Delta::ToolCall { name, .. } => (Kind::Tool, name),
        };
        if let Some(last) = self.messages.last_mut().filter(|r| r.kind == kind && kind != Kind::Tool) {
            last.content.push_str(&content);
        } else {
            self.messages.push(Row {
                kind,
                content,
                target: None,
                timestamp: Local::now(),
            });
        }
    }

    fn bottom(&mut self) {
        self.recalculate_offsets();
        self.scroll_offset = self.messages_height.saturating_sub(self.chat_area.height);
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
            let height = Paragraph::new(message_lines).wrap(Wrap { trim: false }).line_count(self.chat_area.width);
            line_height = line_height.saturating_add(u16::try_from(height).unwrap_or(u16::MAX));
        }
        self.messages_height = line_height;
    }

    fn message_to_lines<'a>(&'a self, message: &'a Row, is_selected: bool, is_last: bool) -> Vec<Line<'a>> {
        // 初始化
        let mut lines = Vec::new();
        let label = match message.kind {
            Kind::Status => "状态".yellow(),
            Kind::Tool => "工具".cyan(),
            Kind::Reasoning => "思考".dark_gray(),
            Kind::User => "You".blue(),
            Kind::Text | Kind::Failure => self.agent_name.as_str().magenta(),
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
        if message.kind == Kind::Reasoning {
            lines.extend(prefixed(&message.content, vec![prefix, "| ".into()]).map(|line| line.dark_gray()));
        } else if message.kind == Kind::Failure {
            lines.extend(prefixed(&message.content, vec![prefix]).map(|line| line.red().bold()));
        } else {
            lines.extend(prefixed(&message.content, vec![prefix]));
        }
        if is_last {
            if self.session.busy() {
                lines.push(Line::from(format!("  {} is talking...", self.agent_name).gray()));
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

#[cfg(test)]
mod tests;
