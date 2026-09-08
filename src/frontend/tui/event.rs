use crate::frontend::tui::hint::HintLevel;
use crate::frontend::tui::{Mode, Tui, styled_textarea};
use arboard::Clipboard;
use chrono::Local;
use ratatui::crossterm::event;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_textarea::TextArea;
use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::response::{Delta, Response};
use shiomi::role::Role;
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

impl<F> Tui<F>
where
    F: Fn(Vec<Message>) -> Result<Response, Error> + Send + Sync + 'static,
{
    pub fn events(&mut self) -> Result<(), Error> {
        if event::poll(Duration::from_millis(1000 / 60))? {
            match event::read()? {
                Event::Key(key_event) if key_event.kind == KeyEventKind::Press => match self.mode {
                    Mode::Insert => self.insert_mode(key_event),
                    Mode::Select => self.select_mode(key_event),
                    Mode::Edit(..) => self.edit_mode(key_event),
                },
                Event::Resize(..) => self.recalculate_offsets(),
                _ => {}
            }
        }

        if let Some(ref receiver) = self.streaming {
            match receiver.try_recv() {
                Ok(Ok(delta)) => {
                    if let Delta::Text(text) = delta {
                        if let Some(last) = self.messages.last_mut() {
                            last.content.push_str(text.as_str());
                            self.recalculate_offsets();
                            let bottom = self.messages_height.saturating_sub(self.chat_area.height);
                            self.scroll_offset = bottom;
                        }
                    }
                }
                Ok(Err(e)) => {
                    self.streaming = None;
                    self.error = Some(e);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.streaming = None,
            }
        }

        if let Some((_, _, created)) = &self.hint {
            if created.elapsed() > Duration::from_secs(5) {
                self.hint = None;
            }
        }

        Ok(())
    }

    fn insert_mode(&mut self, key_event: KeyEvent) {
        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            if let Some((message, level)) = ctrl_input(&mut self.textarea, key_event, &mut self.clipboard) {
                self.hint(message, level);
            };
        } else {
            match key_event.code {
                KeyCode::Esc => {
                    self.mode = Mode::Select;
                    self.selected = self.messages.len().saturating_sub(1);
                }
                KeyCode::Enter if key_event.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.textarea.input(key_event);
                }
                KeyCode::Enter => {
                    if self.streaming.is_none() {
                        let content = self.textarea.lines().join("\n");
                        if content.is_empty() {
                            self.hint("输入为空", HintLevel::Warn);
                            return;
                        }

                        self.textarea.clear();

                        self.messages.push(Message {
                            role: Role::User,
                            content,
                            timestamp: Local::now(),
                        });
                        self.recalculate_offsets();
                        self.scroll_offset = self.messages_height.saturating_sub(self.chat_area.height);
                        self.chat();
                    } else {
                        self.hint("响应尚未结束", HintLevel::Warn);
                    }
                }
                _ => {
                    self.textarea.input(key_event);
                }
            }
        }
    }

    fn select_mode(&mut self, key_event: KeyEvent) {
        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            match key_event.code {
                KeyCode::Up => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down => {
                    let max_scroll = self.messages_height.saturating_sub(self.chat_area.height);
                    self.scroll_offset = (self.scroll_offset + 1).min(max_scroll);
                }
                _ => {}
            }
        } else {
            match key_event.code {
                KeyCode::Char('q') => self.running = false,
                KeyCode::Char('i') => {
                    self.mode = Mode::Insert;
                    self.scroll_offset = self.messages_height.saturating_sub(self.chat_area.height);
                }
                KeyCode::Char('r') => {
                    let selected = &self.messages[self.selected];
                    if selected.role == Role::User {
                        self.messages.truncate(self.selected + 1);
                        self.chat();
                    } else {
                        self.hint("只能重发用户消息", HintLevel::Warn);
                    }
                }
                KeyCode::Enter => {
                    if !self.messages.is_empty() {
                        let mut editing = styled_textarea();
                        editing.insert_str(self.messages[self.selected].content.as_str());

                        self.mode = Mode::Edit(editing);
                    } else {
                        self.hint("没有可编辑的消息", HintLevel::Info);
                    }
                }
                KeyCode::Up => {
                    if !self.messages.is_empty() {
                        self.selected = self.selected.saturating_sub(1);
                        let selected_top = self.offsets[self.selected];
                        if selected_top < self.scroll_offset {
                            self.scroll_offset = selected_top;
                        }
                    }
                }
                KeyCode::Down => {
                    if !self.messages.is_empty() {
                        let last = self.messages.len().saturating_sub(1);
                        self.selected = (self.selected + 1).min(last);

                        let selected_bottom = if self.selected + 1 < self.offsets.len() {
                            self.offsets[self.selected + 1]
                        } else {
                            self.messages_height
                        };
                        let visible_bottom = self.scroll_offset + self.chat_area.height;

                        let selected_top = self.offsets[self.selected];
                        let selected_height = selected_bottom - selected_top;

                        if selected_height > self.chat_area.height {
                            self.scroll_offset = selected_top;
                        } else if selected_bottom > visible_bottom {
                            self.scroll_offset = selected_bottom
                                .saturating_sub(self.chat_area.height)
                                .min(self.messages_height.saturating_sub(self.chat_area.height));
                        }
                    }
                }
                KeyCode::Home => {
                    self.selected = 0;
                    self.scroll_offset = self.offsets[self.selected];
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
        let Mode::Edit(ref mut editing) = self.mode else {
            return;
        };

        if key_event.modifiers.contains(KeyModifiers::CONTROL) {
            if let Some((message, level)) = ctrl_input(editing, key_event, &mut self.clipboard) {
                self.hint(message, level);
            };
        } else {
            match key_event.code {
                KeyCode::Esc => self.mode = Mode::Select,
                KeyCode::Enter if key_event.modifiers.contains(KeyModifiers::SHIFT) => {
                    editing.input(key_event);
                }
                KeyCode::Enter => {
                    let content = editing.lines().join("\n");
                    if !content.is_empty() {
                        let message = &mut self.messages[self.selected];
                        if message.role == Role::User {
                            let role = message.role;
                            self.messages.truncate(self.selected);
                            self.messages.push(Message {
                                role,
                                content,
                                timestamp: Local::now(),
                            });
                            self.chat();
                        } else {
                            message.content = content;
                            message.timestamp = Local::now();
                        }
                        self.mode = Mode::Select;
                    }
                }
                _ => {
                    editing.input(key_event);
                }
            }
        }
    }

    fn chat(&mut self) {
        let messages = self.messages.clone();
        let chat = Arc::clone(&self.chat);
        let (sender, receiver) = mpsc::channel();

        self.streaming = Some(receiver);
        self.messages.push(Message {
            role: Role::Assistant,
            content: "".to_string(),
            timestamp: Local::now(),
        });

        thread::spawn(move || {
            let body = match chat(messages) {
                Ok(body) => body,
                Err(e) => {
                    sender.send(Err(e)).expect(r"¯\_(ツ)_/¯");
                    return;
                }
            };

            for delta in body {
                let delta = match delta {
                    Ok(delta) => delta,
                    Err(e) => {
                        sender.send(Err(e)).expect(r"¯\_(ツ)_/¯");
                        return;
                    }
                };
                sender.send(Ok(delta)).expect(r"¯\_(ツ)_/¯");
            }
        });
    }
}

fn ctrl_input(textarea: &mut TextArea, key_event: KeyEvent, clipboard: &mut Clipboard) -> Option<(&'static str, HintLevel)> {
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
        KeyCode::Char('v') => match clipboard.get_text() {
            Ok(text) => {
                textarea.insert_str(text);
            }
            Err(_) => return Some(("剪贴板不可读", HintLevel::Error)),
        },
        _ => {}
    }
    None
}
