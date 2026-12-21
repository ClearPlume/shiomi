use super::*;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use shiomi::app::{
    Policy,
    approval::{Batch, Choice},
};
use shiomi::tool::{Grant, Outcome, ToolCall, ToolResult, Verdict, describe::summary};

const DEFAULT_NOTE: &str = "用户拒绝了本次工具调用。";

pub(super) struct ToolRow {
    pub call: ToolCall,
    pub index: Option<usize>,
    pub expanded: bool,
    pub running: bool,
    pub result: Option<ToolResult>,
}

fn policy_label(p: Option<Policy>) -> &'static str {
    match p {
        None => "继承",
        Some(Policy::Ask) => "询问",
        Some(Policy::Allow) => "允许",
    }
}

fn cycle(map: &mut std::collections::BTreeMap<String, Policy>, name: String) {
    match map.get(&name) {
        None => {
            map.insert(name, Policy::Ask);
        }
        Some(Policy::Ask) => {
            map.insert(name, Policy::Allow);
        }
        Some(Policy::Allow) => {
            map.remove(&name);
        }
    }
}

impl ToolRow {
    pub fn new(call: ToolCall, index: Option<usize>) -> Self {
        Self {
            call,
            index,
            expanded: false,
            running: false,
            result: None,
        }
    }

    pub fn lines<'a>(&'a self, selected: bool, width: u16, batch: Option<&'a Batch>) -> Vec<Line<'a>> {
        let name = &self.call.name;
        let mut detail = None;
        let state = if let Some(result) = &self.result {
            match &result.outcome {
                Outcome::Executed {
                    grant,
                    success,
                    detail: text,
                } => {
                    detail = Some(text.as_str());
                    let grant = match grant {
                        Grant::Asked => "本次允许",
                        Grant::Policy => "策略允许",
                    };
                    if *success {
                        format!("成功 · {grant}")
                    } else {
                        format!("失败 · {grant}")
                    }
                }
                Outcome::Denied(note) => {
                    detail = note.as_deref();
                    "已拒绝".into()
                }
                Outcome::Aborted => "已中止".into(),
                Outcome::Unresolved => "工具不存在或已禁用".into(),
                Outcome::IncompleteArguments => "参数截断".into(),
                Outcome::InvalidArguments(e) => {
                    detail = Some(e.as_str());
                    "参数错误".into()
                }
            }
        } else if self.running {
            "执行中".to_string()
        } else if self.index.is_some() {
            "生成参数".to_string()
        } else if let Some(batch) = batch
            && let Some(item) = batch.items.iter().find(|i| i.call.identity == self.call.identity)
        {
            let source = if batch.overrides.contains_key(name) { "会话" } else { "继承全局" };
            let decision = match batch.preview(item) {
                None => "待决定",
                Some(Verdict::Allow(Grant::Asked)) => "本次允许",
                Some(Verdict::Allow(Grant::Policy)) => "自动允许",
                Some(Verdict::Deny(_)) => "本次拒绝",
            };
            if let Some(Choice::Deny(note)) = &item.choice {
                detail = note.as_deref();
            }
            format!("{source}{} · {decision}", policy_label(Some(batch.policy(name))))
        } else {
            "等待执行".to_string()
        };
        let args = match self.call.description.as_deref() {
            Some(d) if d.starts_with(name) => d.to_string(),
            Some(d) => format!("{name}  {d}"),
            None => format!("{name}  {}", summary(&self.call.arguments)),
        };
        let mut header = format!(
            "{} {} {state}  {args}",
            if selected { "▎" } else { " " },
            if self.expanded { "▾" } else { "▸" }
        );
        if let Some(text) = self.result.as_ref().and_then(|r| r.description.as_deref()).or(detail) {
            header.push_str(" → ");
            header.push_str(&summary(text));
        }
        let mut header = summary_line(header, width);
        if selected {
            header = header.cyan().bold();
        }
        let mut lines = vec![header];
        if self.expanded {
            lines.push(Line::from(format!("    {name} · {state}")).cyan());
            lines.extend(prefixed(&self.call.arguments, vec!["    参数  ".gray()]));
            if let Some(text) = detail {
                let label = if matches!(self.result.as_ref().map(|r| &r.outcome), Some(Outcome::Executed { .. })) {
                    "    结果  "
                } else {
                    "    说明  "
                };
                lines.extend(prefixed(text, vec![label.gray()]));
            }
        }
        lines
    }
}

// Clip the summary before the wrapping chat paragraph lays it out.
fn summary_line(mut text: String, width: u16) -> Line<'static> {
    if Line::from(text.as_str()).width() > usize::from(width) {
        let mut remaining = usize::from(width.saturating_sub(1));
        for (i, c) in text.char_indices() {
            let mut buf = [0; 4];
            let w = Line::from(&*c.encode_utf8(&mut buf)).width();
            if remaining < w {
                text.truncate(i);
                text.push('…');
                break;
            }
            remaining -= w;
        }
    }
    Line::from(text)
}

impl<F: Fly> Tui<F> {
    pub(super) fn tool_mut(&mut self, id: &str) -> Option<&mut ToolRow> {
        self.messages
            .iter_mut()
            .rev()
            .filter_map(|r| r.tool.as_mut())
            .find(|t| t.call.identity == id)
    }

    pub(super) fn manage(&mut self, key: KeyEvent) {
        let app = self.session.app();

        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Insert;
                self.hint = None;
                self.enter_approval();
            }
            KeyCode::Up => self.tool_index = self.tool_index.saturating_sub(1),
            KeyCode::Down => self.tool_index = (self.tool_index + 1).min(app.tool_names().count().saturating_sub(1)),
            KeyCode::Char(c @ ('e' | 'g' | 's')) if !self.session.busy() && !self.session.read_only() => {
                let Some(name) = app.tool_names().nth(self.tool_index) else { return };
                self.hint = None;
                let mut settings = app.settings(name);
                match c {
                    'e' => settings.enabled = !settings.enabled,
                    'g' => settings.policy = if settings.policy == Policy::Ask { Policy::Allow } else { Policy::Ask },
                    _ => {
                        cycle(&mut self.session.overrides, name.into());
                        return;
                    }
                }
                if let Err(e) = app.set_settings(name, settings) {
                    self.hint(e, HintLevel::Error);
                }
            }
            _ => {}
        }
    }

    pub(super) fn render_tools(&self, frame: &mut ratatui::Frame, area: Rect) {
        let app = self.session.app();
        let mut lines = vec![Line::from("    工具名称              启用    全局策略    会话策略").bold()];
        let start = (self.tool_index + 1).saturating_sub(usize::from(area.height.saturating_sub(2)));
        for (i, name) in app.tool_names().enumerate().skip(start) {
            let setting = app.settings(name);
            let marker = if i == self.tool_index { ">" } else { " " };
            let enabled = if setting.enabled { "[✓]" } else { "[ ]" };
            let global = policy_label(Some(setting.policy));
            let local = policy_label(self.session.overrides.get(name).copied());
            let line = Line::from(format!(" {marker}  {name:<22}{enabled}     {global}        {local}"));
            lines.push(if !setting.enabled {
                line.dark_gray()
            } else if i == self.tool_index {
                line.cyan()
            } else {
                line
            });
        }
        if let Some((msg, _, _)) = &self.hint {
            lines.insert(0, Line::from(msg.as_str()).red());
        }
        frame.render_widget(Paragraph::new(lines), area);
    }

    pub(super) fn enter_approval(&mut self) {
        if self.session.batch().is_some() && matches!(self.mode, Mode::Insert | Mode::Select) {
            self.command = None;
            self.mode = Mode::Approve;
            self.hint = None;
            self.jump(false, true, true);
        }
    }

    fn selected_item(&self) -> Option<usize> {
        let tool = self.messages.get(self.selected)?.tool.as_ref()?;
        self.session
            .batch()?
            .items
            .iter()
            .position(|i| i.failure.is_none() && i.call.identity == tool.call.identity)
    }

    fn jump(&mut self, back: bool, pending: bool, first: bool) {
        let Some(batch) = self.session.batch() else { return };
        let n = self.messages.len();
        for step in 1..=n {
            let i = if first {
                step - 1
            } else if back {
                (self.selected + n - step) % n
            } else {
                (self.selected + step) % n
            };
            if let Some(tool) = &self.messages[i].tool
                && batch
                    .items
                    .iter()
                    .any(|item| item.failure.is_none() && item.call.identity == tool.call.identity && (!pending || batch.pending(item)))
            {
                self.selected = i;
                self.reveal();
                break;
            }
        }
    }

    pub(super) fn approve(&mut self, key: KeyEvent) {
        use KeyCode::*;
        if matches!(key.code, Up | Down | Home | End | Char(' ')) {
            self.select_mode(key);
            return;
        }
        let selected = self.selected_item();
        self.hint = None;
        match key.code {
            Tab | BackTab => self.jump(key.code == BackTab || key.modifiers.contains(KeyModifiers::SHIFT), false, false),
            Enter => {
                if self.session.submit() {
                    self.mode = Mode::Insert;
                    self.bottom();
                } else {
                    self.hint("还有调用待决定", HintLevel::Warn);
                }
            }
            Char(c @ ('1' | '2' | '0' | 'n' | 'p')) => {
                let Some(i) = selected else { return };
                let batch = self.session.batch_mut().unwrap();
                let item = &mut batch.items[i];
                match c {
                    '1' => item.choice = Some(Choice::Once),
                    '2' => item.choice = Some(Choice::Deny(Some(DEFAULT_NOTE.into()))),
                    '0' => item.choice = None,
                    'p' => cycle(&mut batch.overrides, item.call.name.clone()),
                    _ => {
                        if let Some(Choice::Deny(note)) = &item.choice {
                            let mut editor = styled_textarea();
                            editor.insert_str(note.as_deref().unwrap_or_default());
                            self.mode = Mode::Note(editor);
                        } else {
                            self.hint("请先拒绝本次调用", HintLevel::Info);
                        }
                    }
                }
                if matches!(c, '1' | '2') {
                    self.jump(false, true, false);
                }
            }
            _ => {}
        }
    }

    pub(super) fn save_note(&mut self, text: String) {
        if let Some(i) = self.selected_item() {
            self.session.batch_mut().unwrap().items[i].choice = Some(Choice::Deny((!text.is_empty()).then_some(text)));
        }
        self.mode = Mode::Approve;
    }
}
