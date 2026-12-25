use super::{Kind, Row, Target};
use crate::frontend::session::Fly;
use crate::frontend::tui::hint::HintLevel;
use crate::frontend::tui::{Mode, Tui, styled_textarea};
use arboard::Clipboard;
use chrono::Local;
use clap::ValueEnum;
use ratatui::crossterm::event;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_textarea::{CursorMove, TextArea};
use shiomi::error::Error;
use std::time::Duration;

impl<F: Fly> Tui<F> {
    pub fn events(&mut self) -> Result<(), Error> {
        if event::poll(Duration::from_millis(1000 / 60))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => self.key(key),
                _ => {}
            }
        }
        self.poll_flight();
        self.poll_catalog_refresh();
        if let Some((_, _, created)) = &self.hint
            && created.elapsed() > Duration::from_secs(5)
        {
            self.hint = None;
        }

        Ok(())
    }

    pub(super) fn key(&mut self, key: KeyEvent) {
        if self.session.busy() && key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('g') {
            self.session.abort();
            if matches!(self.mode, Mode::Approve | Mode::Note(_)) {
                self.mode = Mode::Insert;
            }
            return;
        }
        match self.mode {
            Mode::Tools => self.manage(key),
            Mode::Model(_) => self.model_key(key),
            Mode::Preset(_) => self.preset_key(key),
            Mode::Think(index) => match key.code {
                KeyCode::Esc => self.mode = Mode::Insert,
                KeyCode::Up => self.mode = Mode::Think(index.saturating_sub(1)),
                KeyCode::Down => self.mode = Mode::Think((index + 1).min(super::THINK.len() - 1)),
                KeyCode::Enter => match self.session.set_reasoning(super::THINK[index]) {
                    Ok(()) => {
                        self.hint = None;
                        self.mode = Mode::Insert;
                    }
                    Err(e) => self.hint(e, HintLevel::Error),
                },
                _ => {}
            },
            Mode::System(_) => self.manage_system(key),
            Mode::Approve => self.approve(key),
            Mode::Note(_) => self.edit_mode(key),
            Mode::Insert if self.command.is_some() => self.command_key(key),
            Mode::Insert => self.insert_mode(key),
            Mode::Select => self.select_mode(key),
            Mode::Edit(..) => self.edit_mode(key),
        }
    }

    pub(super) fn poll_flight(&mut self) {
        if !self.session.busy() {
            return;
        }
        // Bound work per frame so long streams cannot starve keyboard input.
        let mut changed = false;
        for _ in 0..128 {
            match self.session.next_delta(false) {
                Ok(Some(delta)) => {
                    self.preview(delta);
                    changed = true;
                }
                Ok(None) => break,
                Err(e) => {
                    if let Some(mut draft) = self.pending_draft.take() {
                        if !self.textarea.is_empty() {
                            draft.push_str("\n\n");
                        }
                        self.textarea.cancel_selection();
                        self.textarea.move_cursor(CursorMove::Jump(0, 0));
                        self.textarea.insert_str(draft);
                    }
                    self.hint(e, HintLevel::Error);
                    break;
                }
            }
        }
        if !self.session.busy() {
            self.pending_draft = None;
            let selected = self.selected;
            self.rebuild();
            if self.mode != Mode::Insert {
                self.selected = selected.min(self.messages.len().saturating_sub(1));
            }
            changed = true;
        }
        if changed {
            if self.mode == Mode::Insert {
                self.bottom();
            } else {
                self.recalculate_offsets();
                self.scroll_offset = self.scroll_offset.min(self.messages_height.saturating_sub(self.chat_area.height));
            }
        }
        self.enter_approval();
    }

    fn open_command(&mut self, name: &str) -> bool {
        self.hint = None;
        match name {
            "/tools" => self.mode = Mode::Tools,
            "/think" => self.mode = Mode::Think(super::THINK.iter().position(|r| *r == self.session.reasoning()).unwrap_or(0)),
            "/model" | "/preset" => return self.open_selection(name),
            "/system" => match super::system::SystemPage::open(&self.session.app()) {
                Ok(page) => self.mode = Mode::System(page),
                Err(e) => self.hint(e, HintLevel::Error),
            },
            _ => unreachable!(),
        }
        true
    }

    fn apply_command_args(&mut self, name: &str, args: &str) -> bool {
        if args.is_empty() {
            return self.open_command(name);
        }
        if name == "/preset" {
            return self.choose_preset(args);
        }
        self.apply_think_command(args)
    }

    fn apply_think_command(&mut self, input: &str) -> bool {
        let mut words = input.split_whitespace();
        let level = words.next().unwrap();
        if words.next().is_some() {
            self.hint("/think 只接受一个等级", HintLevel::Error);
            return false;
        }
        let Ok(reasoning) = shiomi::request::Reasoning::from_str(level, true) else {
            self.hint("无效的推理等级", HintLevel::Error);
            return false;
        };
        match self.session.set_reasoning(reasoning) {
            Ok(()) => {
                self.hint = None;
                true
            }
            Err(e) => {
                self.hint(e, HintLevel::Error);
                false
            }
        }
    }

    fn command_key(&mut self, key: KeyEvent) {
        let mut command = self.command.take().unwrap();
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter | KeyCode::Tab => {
                if let Some((name, args)) = super::command_args(&command) {
                    if key.code != KeyCode::Enter || !self.apply_command_args(name, args) {
                        self.command = Some(command);
                    }
                } else if let Some((name, _)) = super::commands(&command).nth(self.command_index) {
                    self.open_command(name);
                }
                return;
            }
            KeyCode::Up => self.command_index = self.command_index.saturating_sub(1),
            KeyCode::Down => self.command_index += 1,
            KeyCode::Backspace => {
                command.pop();
                if command.is_empty() {
                    return;
                }
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => command.push(c),
            _ if super::command_args(&command).is_some() => {
                self.command = Some(command);
                return;
            }
            _ => {
                self.textarea.insert_str(command);
                self.insert_mode(key);
                return;
            }
        }
        let count = super::commands(&command).count();
        if count > 0 {
            self.command_index = self.command_index.min(count - 1);
            self.command = Some(command);
        } else if super::command_args(&command).is_some() {
            self.command = Some(command);
        } else {
            self.textarea.insert_str(command);
        }
    }

    fn insert_mode(&mut self, key_event: KeyEvent) {
        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            if let Some((message, level)) = ctrl_input(&mut self.textarea, key_event, &mut self.clipboard) {
                self.hint(message, level);
            };
        } else {
            match key_event.code {
                KeyCode::Char('/') if self.textarea.cursor().1 == 0 => {
                    self.hint = None;
                    self.command_index = 0;
                    self.command = Some("/".into());
                }
                KeyCode::Esc => {
                    self.mode = Mode::Select;
                    self.selected = self.messages.len().saturating_sub(1);
                }
                KeyCode::Enter if key_event.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.textarea.input(key_event);
                }
                KeyCode::Enter => {
                    let input = self.textarea.lines().join("\n");
                    if self.textarea.lines().len() == 1
                        && let Some((name, args)) = super::command_args(&input)
                    {
                        if self.apply_command_args(name, args) {
                            self.textarea.clear();
                        }
                    } else if let Some((name, _)) = super::COMMANDS.into_iter().find(|(name, _)| self.textarea.lines() == [*name]) {
                        if self.open_command(name) {
                            self.textarea.clear();
                        }
                    } else if self.chat(input.clone(), None) {
                        self.pending_draft = Some(input);
                        self.textarea.clear();
                    }
                }
                _ => {
                    self.textarea.input(key_event);
                }
            }
        }
    }

    pub(super) fn reveal(&mut self) {
        self.recalculate_offsets();
        let Some(&top) = self.offsets.get(self.selected) else { return };
        let end = self.offsets.get(self.selected + 1).copied().unwrap_or(self.messages_height);
        self.scroll_offset = self.scroll_offset.max(end.saturating_sub(self.chat_area.height)).min(top);
    }

    pub(super) fn select_mode(&mut self, key_event: KeyEvent) {
        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            match key_event.code {
                KeyCode::Up => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down => {
                    let max_scroll = self.messages_height.saturating_sub(self.chat_area.height);
                    self.scroll_offset = self.scroll_offset.saturating_add(1).min(max_scroll);
                }
                _ => {}
            }
        } else {
            match key_event.code {
                KeyCode::Char('q') => self.running = false,
                KeyCode::Char('e') => {
                    self.show_environment = !self.show_environment;
                    self.reveal();
                }
                KeyCode::Char('i') => {
                    self.mode = Mode::Insert;
                    self.scroll_offset = self.messages_height.saturating_sub(self.chat_area.height);
                }
                KeyCode::Char('r') | KeyCode::Enter => {
                    if self.session.busy() || self.session.read_only() {
                        self.hint(if self.session.busy() { "响应尚未结束" } else { "会话只读" }, HintLevel::Warn);
                        return;
                    }
                    let Some(row) = self.messages.get(self.selected) else { return };
                    if key_event.code == KeyCode::Char('r') {
                        if let Some(Target::Directive(turn)) = row.target {
                            self.chat(row.content.clone(), Some(turn));
                        } else {
                            self.hint("只能重发用户消息", HintLevel::Warn);
                        }
                    } else if row.target.is_some() {
                        let mut editing = styled_textarea();
                        editing.insert_str(&row.content);
                        self.mode = Mode::Edit(editing);
                    } else {
                        self.hint("只能编辑用户输入或模型正文", HintLevel::Info);
                    }
                }
                KeyCode::Char(' ') => {
                    if let Some(tool) = self.messages.get_mut(self.selected).and_then(|r| r.tool.as_mut()) {
                        tool.expanded = !tool.expanded;
                        self.reveal();
                    }
                }
                KeyCode::Up | KeyCode::Down => {
                    self.selected = if key_event.code == KeyCode::Up {
                        self.selected.saturating_sub(1)
                    } else {
                        (self.selected + 1).min(self.messages.len().saturating_sub(1))
                    };
                    self.reveal();
                }
                KeyCode::Home => {
                    self.selected = 0;
                    self.scroll_offset = 0;
                }
                KeyCode::End => {
                    self.selected = self.messages.len().saturating_sub(1);
                    self.scroll_offset = self.messages_height.saturating_sub(self.chat_area.height);
                }
                _ => {}
            }
        }
    }

    fn edit_mode(&mut self, key_event: KeyEvent) {
        let note = matches!(self.mode, Mode::Note(_));
        let (Mode::Edit(ref mut editing) | Mode::Note(ref mut editing)) = self.mode else {
            return;
        };

        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            if let Some((message, level)) = ctrl_input(editing, key_event, &mut self.clipboard) {
                self.hint(message, level);
            };
        } else {
            match key_event.code {
                KeyCode::Esc => self.mode = if note { Mode::Approve } else { Mode::Select },
                KeyCode::Enter if key_event.modifiers.contains(KeyModifiers::SHIFT) => {
                    editing.input(key_event);
                }
                KeyCode::Enter => {
                    let content = editing.lines().join("\n");
                    if note {
                        self.save_note(content);
                        return;
                    }
                    if content.is_empty() {
                        return;
                    }
                    match self.messages[self.selected].target {
                        Some(Target::Directive(turn)) => {
                            if self.chat(content, Some(turn)) {
                                self.mode = Mode::Insert;
                            }
                        }
                        Some(Target::Text(turn, burn, element)) => {
                            self.mode = Mode::Insert;
                            match self.session.edit_text(turn, burn, element, content) {
                                Ok(()) => {
                                    self.hint = None;
                                    self.rebuild();
                                    self.bottom();
                                }
                                Err(e) => self.hint(e, HintLevel::Error),
                            }
                        }
                        None => self.mode = Mode::Select,
                    }
                }
                _ => {
                    editing.input(key_event);
                }
            }
        }
    }

    fn chat(&mut self, content: String, replace: Option<usize>) -> bool {
        if let Err(e) = self.session.send(content.clone(), replace) {
            self.hint(e, HintLevel::Warn);
            return false;
        }
        self.hint = None;
        self.rebuild();
        self.selected = self.messages.len();
        self.messages.push(Row {
            tool: None,
            kind: Kind::User,
            target: None,
            content,
            timestamp: Local::now(),
        });
        self.bottom();
        true
    }
}

fn ctrl_input(textarea: &mut TextArea, key_event: KeyEvent, clipboard: &mut Option<Clipboard>) -> Option<(&'static str, HintLevel)> {
    fn access(clipboard: &mut Option<Clipboard>) -> Option<&mut Clipboard> {
        if clipboard.is_none() {
            *clipboard = Clipboard::new().ok();
        }
        clipboard.as_mut()
    }
    match key_event.code {
        KeyCode::Char('a') => textarea.select_all(),
        KeyCode::Char('z') => {
            textarea.undo();
        }
        KeyCode::Char('y') => {
            textarea.redo();
        }
        KeyCode::Char(c @ ('c' | 'x')) => {
            if !textarea.is_selecting() {
                return Some(("未选中文本", HintLevel::Info));
            }
            let Some(clipboard) = access(clipboard) else {
                return Some(("剪贴板不可用", HintLevel::Error));
            };
            if c == 'c' {
                textarea.copy()
            } else {
                textarea.cut();
            }
            return clipboard
                .set_text(textarea.yank_text())
                .err()
                .map(|_| ("剪贴板写入失败", HintLevel::Error));
        }
        KeyCode::Char('v') => match access(clipboard).and_then(|c| c.get_text().ok()) {
            Some(text) => {
                textarea.insert_str(text);
            }
            None => return Some(("剪贴板不可读", HintLevel::Error)),
        },
        _ => {}
    }
    None
}
