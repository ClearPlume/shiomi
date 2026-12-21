use super::{Fly, HintLevel, Mode, Tui};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    prelude::{Line, Stylize},
    widgets::{Block, Paragraph, Wrap},
};
use shiomi::{app::Shiomi, error::Error};
use std::{fs, path::PathBuf};

pub(super) struct SystemPage {
    dir: PathBuf,
    files: Vec<String>,
    // Row zero is the fixed entry. Rows 1..=enabled follow the loading order.
    enabled: usize,
    selected: usize,
    pub(super) preview: Option<String>,
    scroll: u16,
}

impl SystemPage {
    pub(super) fn open(app: &Shiomi) -> Result<Self, Error> {
        let dir = app.home().ok_or_else(|| Error::Session("未指定实例工作区".into()))?.join("system");
        let mut files = vec!["AGENTS.md".to_owned()];
        files.extend(app.system_files());
        let enabled = files.len() - 1;
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else { continue };
            if !name.eq_ignore_ascii_case("AGENTS.md") && !files[..=enabled].contains(&name) {
                files.push(name);
            }
        }
        files[enabled + 1..].sort();
        Ok(Self {
            dir,
            files,
            enabled,
            selected: 0,
            preview: None,
            scroll: 0,
        })
    }

    fn change(&mut self, app: &Shiomi, key: KeyEvent) -> Result<(), Error> {
        let i = self.selected;
        let mut files = self.files.clone();
        let mut enabled = self.enabled;
        let selected = match key.code {
            KeyCode::Char('e') if i > enabled => {
                fs::read_to_string(self.dir.join(&files[i]))?;
                enabled += 1;
                let name = files.remove(i);
                files.insert(enabled, name);
                enabled
            }
            KeyCode::Char('e') if i > 0 => {
                let name = files.remove(i);
                enabled -= 1;
                let pos = enabled + 1 + files[enabled + 1..].partition_point(|other| other < &name);
                files.insert(pos, name);
                pos
            }
            KeyCode::Up if i > 1 && i <= enabled => {
                files.swap(i, i - 1);
                i - 1
            }
            KeyCode::Down if i > 0 && i < enabled => {
                files.swap(i, i + 1);
                i + 1
            }
            _ => return Ok(()),
        };
        app.set_system_files(files[1..enabled + 1].to_vec())?;
        self.files = files;
        self.enabled = enabled;
        self.selected = selected;
        Ok(())
    }

    fn handle(&mut self, app: &Shiomi, key: KeyEvent, locked: bool) -> Result<(), Error> {
        if self.preview.is_some() {
            match key.code {
                KeyCode::Esc => self.preview = None,
                KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
                KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
                KeyCode::Home => self.scroll = 0,
                KeyCode::End => self.scroll = u16::MAX,
                _ => {}
            }
            return Ok(());
        }
        match key.code {
            KeyCode::Up | KeyCode::Down if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if !locked {
                    self.change(app, key)?;
                }
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(self.files.len() - 1),
            KeyCode::Char('e') if !locked => self.change(app, key)?,
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.preview = Some(fs::read_to_string(self.dir.join(&self.files[self.selected]))?);
                self.scroll = 0;
            }
            KeyCode::Char('r') => {
                let mut next = Self::open(app)?;
                next.selected = next.files.iter().position(|f| f == &self.files[self.selected]).unwrap_or(0);
                *self = next;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn render(&mut self, frame: &mut Frame, area: Rect, hint: Option<&str>) {
        if let Some(content) = &self.preview {
            let block = Block::bordered().title(self.files[self.selected].as_str());
            let inner = block.inner(area);
            let body = Paragraph::new(content.as_str()).wrap(Wrap { trim: false });
            let max = body.line_count(inner.width).saturating_sub(inner.height as usize);
            self.scroll = self.scroll.min(u16::try_from(max).unwrap_or(u16::MAX));
            frame.render_widget(body.block(block).scroll((self.scroll, 0)), area);
            return;
        }
        let mut lines = vec![Line::from("  系统指令 · 按顺序加载 · 修改仅对新会话生效").bold()];
        if let Some(msg) = hint {
            lines.push(Line::from(msg).red());
        }
        let visible = (area.height as usize).saturating_sub(lines.len());
        let start = (self.selected + 1).saturating_sub(visible);
        for (i, name) in self.files.iter().enumerate().skip(start).take(visible) {
            let status = if i == 0 {
                "固定".to_owned()
            } else if i <= self.enabled {
                format!("{i:>4}")
            } else {
                "禁用".to_owned()
            };
            let marker = if i == self.selected { "›" } else { " " };
            let line = Line::from(format!(" {marker}  {status}  {name}"));
            lines.push(if i == self.selected {
                line.cyan().bold()
            } else if i > self.enabled {
                line.dark_gray()
            } else {
                line
            });
        }
        frame.render_widget(Paragraph::new(lines), area);
    }
}

impl<F: Fly> Tui<F> {
    pub(super) fn manage_system(&mut self, key: KeyEvent) {
        let Mode::System(page) = &mut self.mode else { return };
        self.hint = None;
        if key.code == KeyCode::Esc && page.preview.is_none() {
            self.mode = Mode::Insert;
            self.enter_approval();
            return;
        }
        if let Err(e) = page.handle(&self.session.app(), key, self.session.busy() || self.session.read_only()) {
            self.hint(e, HintLevel::Error);
        }
    }
}
