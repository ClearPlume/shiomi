use super::{Fly, HintLevel, Mode, Tui};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Constraint, Layout, Rect},
    prelude::{Line, Stylize},
    widgets::{Block, Paragraph, Wrap},
};
use shiomi::{
    app::{Shiomi, preset::ResolvedPreset},
    catalog::{CatalogView, ModelInfo},
    error::Error,
    provider::ProviderId,
    request::Reasoning,
};
use std::thread;

const PROVIDERS: [ProviderId; 7] = [
    ProviderId::DeepSeek,
    ProviderId::Google,
    ProviderId::OpenAI,
    ProviderId::OpenRouter,
    ProviderId::Anthropic,
    ProviderId::XAI,
    ProviderId::Xiaomi,
];

pub(super) struct ModelPage {
    provider: usize,
    catalog: CatalogView,
    query: String,
    searching: bool,
    selected: usize,
}

impl ModelPage {
    fn open(app: &Shiomi, provider: usize) -> Self {
        Self {
            provider,
            catalog: catalog_view(app, provider),
            query: String::new(),
            searching: false,
            selected: 0,
        }
    }

    fn matches(&self) -> impl Iterator<Item = &ModelInfo> {
        let query = self.query.to_lowercase();
        self.catalog.models.iter().filter(move |model| {
            query.is_empty()
                || model.id.to_lowercase().contains(&query)
                || model.name.as_ref().is_some_and(|name| name.to_lowercase().contains(&query))
        })
    }

    fn render(&self, frame: &mut Frame, area: Rect, refreshing: bool, hint: Option<&str>) {
        let status = self.catalog.updated_at.map_or_else(
            || "目录不可用".into(),
            |time| format!("上次更新 {}", time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")),
        );
        let refresh_status = if refreshing { " · 正在刷新" } else { "" };
        let controls = if self.searching {
            "输入搜索词 · Enter 筛选 · Esc 清除"
        } else {
            "←→ 服务商 · / 搜索 · r 刷新 · ↑↓ 移动 · Enter 选择 · Esc 返回"
        };
        let title = format!("{} · {status}{refresh_status}", PROVIDERS[self.provider].key());
        let results: Vec<_> = self.matches().collect();
        let details = results.get(self.selected).and_then(|m| m.description.as_deref()).unwrap_or_default();
        let block = Block::bordered().title(title).title_bottom(controls);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [header, list, detail] = inner.layout(&Layout::vertical([
            Constraint::Length(1 + u16::from(self.catalog.error.is_some())),
            Constraint::Fill(1),
            Constraint::Length(if details.is_empty() && hint.is_none() { 0 } else { 3 }),
        ]));
        let mut lines = vec![Line::from(format!("搜索  {}  ·  {} 项", self.query, results.len()))];
        if let Some(error) = &self.catalog.error {
            lines.push(Line::from(error.as_str()).yellow());
        }
        frame.render_widget(Paragraph::new(lines), header);
        let start = self.selected.saturating_sub(usize::from(list.height).saturating_sub(1));
        let lines: Vec<_> = results
            .into_iter()
            .enumerate()
            .skip(start)
            .take(list.height.into())
            .map(|(i, model)| {
                let marker = if i == self.selected { "›" } else { " " };
                let name = model.name.as_deref().filter(|name| *name != model.id).unwrap_or("");
                let line = Line::from(format!("{marker} {}  {name}", model.id));
                if i == self.selected { line.cyan() } else { line }
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), list);
        let line = hint.map_or_else(|| Line::from(details), |message| Line::from(message).red());
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), detail);
    }
}

fn catalog_view(app: &Shiomi, provider: usize) -> CatalogView {
    app.catalog_view(PROVIDERS[provider]).unwrap_or_else(|error| CatalogView {
        models: Vec::new(),
        updated_at: None,
        error: Some(error.to_string()),
    })
}

pub(super) struct PresetPage {
    rows: Vec<(String, Result<ResolvedPreset, String>)>,
    selected: usize,
}

impl PresetPage {
    fn open(app: &Shiomi) -> Self {
        Self {
            rows: app.presets().into_iter().collect(),
            selected: 0,
        }
    }

    fn render(&self, frame: &mut Frame, area: Rect, hint: Option<&str>) {
        let block = Block::bordered()
            .title("选择预设")
            .title_bottom("↑↓ 移动 · Enter 选择 · r 重读 · Esc 返回");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [list, detail] = inner.layout(&Layout::vertical([Constraint::Fill(1), Constraint::Length(4)]));
        let start = self.selected.saturating_sub(usize::from(list.height).saturating_sub(1));
        let mut lines: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .skip(start)
            .take(list.height.into())
            .map(|(i, (name, result))| {
                let marker = if i == self.selected { "›" } else { " " };
                let line = Line::from(format!("{marker} {name}"));
                if result.is_err() {
                    line.red()
                } else if i == self.selected {
                    line.cyan()
                } else {
                    line
                }
            })
            .collect();
        if self.rows.is_empty() {
            lines.push(Line::from("没有配置预设"));
        }
        frame.render_widget(Paragraph::new(lines), list);
        let entry = self.rows.get(self.selected).map(|(_, result)| match result {
            Ok(preset) => {
                let binding = preset.engine.binding();
                Line::from(format!(
                    "{} · {} · {} · {:?}",
                    binding.provider, binding.model, binding.protocol, preset.reasoning
                ))
            }
            Err(error) => Line::from(error.as_str()).red(),
        });
        let lines: Vec<_> = entry.into_iter().chain(hint.map(|message| Line::from(message).red())).collect();
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), detail);
    }
}

#[test]
fn model_search_matches_names_and_ids_without_reordering() {
    let model = |id: &str, name: &str| ModelInfo {
        id: id.into(),
        name: Some(name.into()),
        description: None,
        created_at: None,
    };
    let page = ModelPage {
        provider: 0,
        catalog: CatalogView {
            models: vec![model("first", "Flash"), model("ignored", "Pro"), model("flash-v2", "Second")],
            updated_at: None,
            error: None,
        },
        query: "FLASH".into(),
        searching: false,
        selected: 0,
    };
    assert_eq!(page.matches().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["first", "flash-v2"]);
}

impl<F: Fly> Tui<F> {
    pub(super) fn open_selection(&mut self, command: &str) -> bool {
        if let Err(error) = self.session.check_selection() {
            self.hint(error, HintLevel::Error);
            return false;
        }
        let app = self.session.app();
        self.mode = if command == "/model" {
            let provider = self
                .session
                .program()
                .binding
                .as_ref()
                .and_then(|binding| PROVIDERS.iter().position(|p| p.key().eq_ignore_ascii_case(&binding.provider)))
                .unwrap_or(0);
            Mode::Model(ModelPage::open(&app, provider))
        } else {
            Mode::Preset(PresetPage::open(&app))
        };
        true
    }

    pub(super) fn choose_preset(&mut self, name: &str) -> bool {
        let result = self.session.check_selection().and_then(|()| {
            let preset = self.session.app().resolve_preset(name)?;
            self.session.select(preset.engine, preset.reasoning)
        });
        self.finish_selection(result)
    }

    fn finish_selection(&mut self, result: Result<(), Error>) -> bool {
        match result {
            Ok(()) => {
                self.mode = Mode::Insert;
                self.hint = None;
                true
            }
            Err(error) => {
                self.hint(error, HintLevel::Error);
                false
            }
        }
    }

    pub(super) fn model_key(&mut self, key: KeyEvent) {
        let Mode::Model(page) = &mut self.mode else { return };
        if page.searching {
            match key.code {
                KeyCode::Enter => page.searching = false,
                KeyCode::Esc => {
                    page.searching = false;
                    page.query.clear();
                    page.selected = 0;
                }
                KeyCode::Backspace => {
                    page.query.pop();
                    page.selected = 0;
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    page.query.push(c);
                    page.selected = 0;
                }
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.mode = Mode::Insert,
            KeyCode::Left | KeyCode::Right => {
                let step = if key.code == KeyCode::Right { 1 } else { PROVIDERS.len() - 1 };
                *page = ModelPage::open(&self.session.app(), (page.provider + step) % PROVIDERS.len());
            }
            KeyCode::Char('/') => page.searching = true,
            KeyCode::Char('r') if self.refresh.is_none() => {
                let provider = PROVIDERS[page.provider];
                let app = self.session.app();
                match thread::Builder::new().spawn(move || app.refresh_catalog(provider).map(|_| ())) {
                    Ok(refresh) => self.refresh = Some((provider, refresh)),
                    Err(error) => self.hint(error, HintLevel::Error),
                }
            }
            KeyCode::Up => page.selected = page.selected.saturating_sub(1),
            KeyCode::Down => page.selected = (page.selected + 1).min(page.matches().count().saturating_sub(1)),
            KeyCode::Enter => {
                let provider = PROVIDERS[page.provider];
                let Some(id) = page.matches().nth(page.selected).map(|model| model.id.clone()) else {
                    return;
                };
                let result = self
                    .session
                    .app()
                    .resolve_model(provider, &id)
                    .and_then(|engine| self.session.select(engine, Reasoning::Default));
                self.finish_selection(result);
            }
            _ => {}
        }
    }

    pub(super) fn preset_key(&mut self, key: KeyEvent) {
        let Mode::Preset(page) = &mut self.mode else { return };
        match key.code {
            KeyCode::Esc => self.mode = Mode::Insert,
            KeyCode::Up => page.selected = page.selected.saturating_sub(1),
            KeyCode::Down => page.selected = (page.selected + 1).min(page.rows.len().saturating_sub(1)),
            KeyCode::Enter => {
                if let Some(name) = page.rows.get(page.selected).map(|(name, _)| name.clone()) {
                    self.choose_preset(&name);
                }
            }
            KeyCode::Char('r') => {
                let app = self.session.app();
                match app.reload_presets() {
                    Ok(()) => {
                        self.hint = None;
                        page.reload(&app);
                    }
                    Err(error) => self.hint(error, HintLevel::Error),
                }
            }
            _ => {}
        }
    }

    pub(super) fn poll_catalog_refresh(&mut self) {
        if !self.refresh.as_ref().is_some_and(|(_, refresh)| refresh.is_finished()) {
            return;
        }
        match self.refresh.take().unwrap().1.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => self.hint(error, HintLevel::Error),
            Err(_) => self.hint("模型目录刷新线程异常退出", HintLevel::Error),
        }
        let app = self.session.app();
        match &mut self.mode {
            Mode::Model(page) => {
                let id = page.matches().nth(page.selected).map(|model| model.id.clone());
                page.catalog = catalog_view(&app, page.provider);
                let selected = id.and_then(|id| page.matches().position(|model| model.id == id)).unwrap_or(0);
                page.selected = selected;
            }
            Mode::Preset(page) => page.reload(&app),
            _ => {}
        }
    }

    pub(super) fn render_selection(&self, frame: &mut Frame, area: Rect) {
        let hint = self.hint.as_ref().map(|h| h.0.as_str());
        match &self.mode {
            Mode::Model(page) => {
                let refreshing = self.refresh.as_ref().is_some_and(|(provider, _)| *provider == PROVIDERS[page.provider]);
                page.render(frame, area, refreshing, hint);
            }
            Mode::Preset(page) => page.render(frame, area, hint),
            _ => unreachable!(),
        }
    }
}

impl PresetPage {
    fn reload(&mut self, app: &Shiomi) {
        let mut next = Self::open(app);
        if let Some((name, _)) = self.rows.get(self.selected) {
            next.selected = next.rows.iter().position(|(other, _)| other == name).unwrap_or(0);
        }
        *self = next;
    }
}
