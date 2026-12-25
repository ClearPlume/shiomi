mod event;
mod hint;
mod render;
mod selection;
mod system;
mod tools;
use std::collections::HashSet;
use tools::ToolRow;

use super::session::{Fly, Session};
use crate::frontend::tui::hint::HintLevel;
use arboard::Clipboard;
use chrono::{DateTime, Local};
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use ratatui::prelude::{Color, Line, Stylize};
use ratatui::text::{Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui_textarea::{TextArea, WrapMode};
use shiomi::error::Error;
use shiomi::flight::response::Delta;
use shiomi::program::{content::Content, launch::Landing};
use shiomi::request::Reasoning;
use std::fmt::Display;
use std::time::Instant;

const SKY_BLUE: Color = Color::Rgb(125, 195, 255);
const SAKURA_PINK: Color = Color::Rgb(255, 155, 232);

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
    tool: Option<ToolRow>,
    kind: Kind,
    target: Option<Target>,
    content: String,
    timestamp: DateTime<Local>,
}

pub struct Tui<F> {
    startup: Vec<Line<'static>>,
    session: Session<F>,
    textarea: TextArea<'static>,
    pending_draft: Option<String>,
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
    command: Option<String>,
    command_index: usize,
    show_environment: bool,
    tool_index: usize,
    progress: Option<(usize, usize)>,
    refresh: Option<(shiomi::provider::ProviderId, std::thread::JoinHandle<Result<(), Error>>)>,
}

const COMMANDS: [(&str, &str); 5] = [
    ("/tools", "工具管理"),
    ("/system", "系统指令"),
    ("/think", "推理等级"),
    ("/model", "选择模型"),
    ("/preset", "选择预设"),
];

const THINK: [Reasoning; 5] = [Reasoning::Default, Reasoning::None, Reasoning::Low, Reasoning::Medium, Reasoning::Max];

fn command_args(input: &str) -> Option<(&str, &str)> {
    let (name, args) = input.split_once(char::is_whitespace)?;
    matches!(name, "/think" | "/preset").then_some((name, args.trim()))
}

fn commands(prefix: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    COMMANDS.into_iter().filter(move |(name, _)| name.starts_with(prefix))
}

enum Mode {
    Insert,
    Select,
    Tools,
    Think(usize),
    Model(selection::ModelPage),
    Preset(selection::PresetPage),
    System(system::SystemPage),
    Approve,
    Note(TextArea<'static>),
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
            Mode::Tools => write!(f, "Tools"),
            Mode::Think(_) => write!(f, "Think"),
            Mode::Model(_) => write!(f, "Model"),
            Mode::Preset(_) => write!(f, "Preset"),
            Mode::System(_) => write!(f, "System"),
            Mode::Approve => write!(f, "Approve"),
            Mode::Note(..) => write!(f, "拒绝附言"),
            Mode::Edit(..) => write!(f, "Edit"),
        }
    }
}

impl<F: Fly> Tui<F> {
    pub fn new(mut session: Session<F>) -> Self {
        session.interactive = true;
        let mut textarea = styled_textarea();
        textarea.set_placeholder_text("Write a message...");
        let mut tui = Self {
            startup: Vec::new(),
            session,
            textarea,
            pending_draft: None,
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
            command: None,
            command_index: 0,
            show_environment: false,
            tool_index: 0,
            progress: None,
            refresh: None,
        };
        tui.rebuild();
        tui
    }

    // Rows are disposable. Only the landed trajectory supplies editable addresses.
    fn rebuild(&mut self) {
        let expanded: HashSet<_> = self
            .messages
            .iter()
            .filter_map(|r| r.tool.as_ref())
            .filter(|t| t.expanded)
            .map(|t| t.call.identity.clone())
            .collect();
        self.messages.clear();
        self.progress = None;
        for (turn, launch) in self.session.program().launches.iter().enumerate() {
            let timestamp = launch.launched;
            self.messages.push(Row {
                tool: None,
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
                        Content::ToolCall(call) => {
                            let mut tool = ToolRow::new(call.clone(), None);
                            tool.result = burn.results.iter().find(|r| r.identity == call.identity).cloned();
                            tool.expanded = expanded.contains(&call.identity);
                            self.messages.push(Row {
                                kind: Kind::Tool,
                                target: None,
                                content: call.name.clone(),
                                timestamp,
                                tool: Some(tool),
                            });
                            continue;
                        }
                    };
                    self.messages.push(Row {
                        tool: None,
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
                    Landing::Length
                        if launch.trajectory.len() == shiomi::flight::MAX_BURNS
                            && launch.trajectory.last().is_some_and(|b| !b.results.is_empty()) =>
                    {
                        (Kind::Status, "本轮执行已达上限（20 步），等待下一步指示。".into())
                    }
                    Landing::Length => (Kind::Status, "达到长度限制".into()),
                    Landing::ContentFilter => (Kind::Status, "内容被过滤".into()),
                    Landing::Aborted => (Kind::Status, "响应已中止".into()),
                    Landing::Failed(reason) => (Kind::Failure, format!("✗ {reason}")),
                };
                self.messages.push(Row {
                    tool: None,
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
            Delta::ToolCall { index, call } => {
                self.messages.push(Row {
                    kind: Kind::Tool,
                    content: call.name.clone(),
                    target: None,
                    timestamp: Local::now(),
                    tool: Some(ToolRow::new(call, Some(index))),
                });
                return;
            }
            Delta::Arguments { index, fragment } => {
                if let Some(t) = self
                    .messages
                    .iter_mut()
                    .rev()
                    .filter_map(|r| r.tool.as_mut())
                    .find(|t| t.index == Some(index))
                {
                    t.call.arguments.push_str(&fragment);
                }
                return;
            }
            Delta::Prepared { identity, description } => {
                if let Some(t) = self.tool_mut(&identity) {
                    t.index = None;
                    t.call.description = Some(description);
                }
                return;
            }
            Delta::Started { identity, position, total } => {
                self.progress = Some((position, total));
                if let Some(t) = self.tool_mut(&identity) {
                    t.running = true;
                }
                return;
            }
            Delta::Finished(result) => {
                if let Some(t) = self.tool_mut(&result.identity) {
                    let running = t.running;
                    t.index = None;
                    t.running = false;
                    t.result = Some(result);
                    if running {
                        self.progress = None;
                    }
                }
                return;
            }
        };
        if let Some(last) = self.messages.last_mut().filter(|r| r.kind == kind) {
            last.content.push_str(&content);
        } else {
            self.messages.push(Row {
                tool: None,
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

    pub fn main_loop(&mut self, terminal: &mut DefaultTerminal, startup: Vec<Line<'static>>) -> Result<(), Error> {
        self.startup = startup;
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

        for index in 0..self.messages.len() {
            self.offsets.push(line_height);
            let message_lines = self.message_to_lines(index);
            let height = Paragraph::new(message_lines).wrap(Wrap { trim: false }).line_count(self.chat_area.width);
            line_height = line_height.saturating_add(u16::try_from(height).unwrap_or(u16::MAX));
        }
        self.messages_height = line_height;
    }

    fn message_to_lines(&self, index: usize) -> Vec<Line<'_>> {
        let message = &self.messages[index];
        let next = self.messages.get(index + 1);
        let selected = index == self.selected && matches!(self.mode, Mode::Select | Mode::Approve | Mode::Note(_));
        let mut lines = Vec::new();
        if self.show_environment && message.kind == Kind::User {
            let launches = &self.session.program().launches;
            let (environment, prior) = match message.target {
                Some(Target::Directive(turn)) => (&launches[turn].environment, &launches[..turn]),
                _ => (self.session.environment(), launches.as_slice()),
            };
            if let Some(context) = environment.context_after(prior.last()) {
                lines.extend(context.lines().map(|line| Line::from(format!("  {line}")).dark_gray()));
            }
        }

        // A user row starts each Launch. Attach the reply header to its first
        // element so that navigation and editing still address individual rows.
        let first_reply = index == 0 || self.messages[index - 1].kind == Kind::User;
        let label = match message.kind {
            Kind::User => Some("You".fg(SKY_BLUE)),
            Kind::Status => Some("状态".yellow()),
            _ if first_reply => Some("Agent".fg(SAKURA_PINK)),
            _ => None,
        };
        if let Some(label) = label {
            lines.push(Line::from(vec![
                if selected { "▎ ".light_blue() } else { "  ".light_blue() },
                label,
                " / ".into(),
                message.timestamp.format("%m-%d %H:%M").to_string().cyan(),
            ]));
        }

        let prefix = if selected { "▎>".light_blue() } else { "  ".light_blue() };
        let show_empty = message.content.is_empty() && (next.is_some() || !self.session.busy());
        if let Some(tool) = &message.tool {
            lines.extend(tool.lines(selected, self.chat_area.width, self.session.batch()));
        } else if message.kind == Kind::Reasoning {
            let text = if show_empty { "思考（无可见内容）" } else { &message.content };
            lines.extend(prefixed(text, vec![prefix, "│ ".into()]).map(|line| line.dark_gray()));
        } else if message.kind == Kind::Text && show_empty {
            lines.extend(prefixed("正文（无可见内容）", vec![prefix]).map(|line| line.dark_gray()));
        } else if message.kind == Kind::Failure {
            lines.extend(prefixed(&message.content, vec![prefix]).map(|line| line.red().bold()));
        } else {
            lines.extend(prefixed(&message.content, vec![prefix]));
        }
        if next.is_some_and(|row| message.kind != Kind::Tool || row.kind != Kind::Tool) {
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
