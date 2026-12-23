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
        let mut authorization = None;
        let state;
        if let Some(result) = &self.result {
            state = match &result.outcome {
                Outcome::Executed {
                    grant,
                    success,
                    detail: text,
                } => {
                    detail = Some(text.as_str());
                    authorization = Some(match grant {
                        Grant::Asked => "本次允许",
                        Grant::Policy => "策略允许",
                    });
                    if *success { Span::default() } else { "失败".red().bold() }
                }
                Outcome::Denied(note) => {
                    detail = note.as_deref();
                    "已拒绝".yellow()
                }
                Outcome::Aborted => "已中止".yellow(),
                Outcome::Unresolved => "工具不存在或已禁用".red(),
                Outcome::IncompleteArguments => "参数截断".red(),
                Outcome::InvalidArguments(e) => {
                    detail = Some(e.as_str());
                    "参数错误".red()
                }
            };
        } else if self.running {
            state = "执行中".green();
        } else if self.index.is_some() {
            state = "生成参数".dark_gray();
        } else if let Some(batch) = batch
            && let Some(item) = batch.items.iter().find(|i| i.call.identity == self.call.identity)
        {
            let source = if batch.overrides.contains_key(name) { "会话" } else { "继承全局" };
            let decision = batch.preview(item);
            let label = match &decision {
                None => "待决定",
                Some(Verdict::Allow(Grant::Asked)) => "本次允许",
                Some(Verdict::Allow(Grant::Policy)) => "自动允许",
                Some(Verdict::Deny(_)) => "本次拒绝",
            };
            if let Some(Choice::Deny(note)) = &item.choice {
                detail = note.as_deref();
            }
            let status = format!("{source}{} · {label}", policy_label(Some(batch.policy(name))));
            state = if decision.is_none() { status.yellow().bold() } else { status.gray() };
        } else {
            state = "等待执行".dark_gray();
        }
        let args = match self.call.description.as_deref() {
            Some(d) if d == name && self.call.arguments == "{}" => String::new(),
            Some(d) => d.strip_prefix(name).and_then(|s| s.strip_prefix("  ")).unwrap_or(d).to_owned(),
            None => summary(&self.call.arguments),
        };
        let mut header = Line::from(vec![
            if selected { "▎ ".light_blue().bold() } else { "  ".into() },
            if self.expanded { "▾ ".dark_gray() } else { "▸ ".dark_gray() },
            name.as_str().cyan(),
        ]);
        if !state.content.is_empty() {
            header.push_span("  ");
            header.push_span(state);
        }
        if !args.is_empty() {
            header.push_span("  ");
            header.push_span(args.gray());
        }
        if let Some(text) = self.result.as_ref().and_then(|r| r.description.as_deref()).or(detail) {
            header.push_span(" → ".dark_gray());
            header.push_span(summary(text).dark_gray());
        }
        let mut lines = vec![summary_line(header, width)];
        if self.expanded {
            if let Some(grant) = authorization {
                lines.push(Line::from(vec!["    授权  ".gray(), grant.into()]));
            }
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
fn summary_line(mut line: Line<'_>, width: u16) -> Line<'_> {
    if line.width() <= usize::from(width) {
        return line;
    }
    if width == 0 {
        return Line::default();
    }
    let mut remaining = usize::from(width - 1);
    for (index, span) in line.spans.iter_mut().enumerate() {
        if span.width() <= remaining {
            remaining -= span.width();
            continue;
        }
        let mut end = 0;
        for symbol in span.styled_graphemes(ratatui::prelude::Style::default()) {
            let w = Span::raw(symbol.symbol).width();
            if w > remaining {
                break;
            }
            remaining -= w;
            end += symbol.symbol.len();
        }
        span.content.to_mut().truncate(end);
        line.spans.truncate(index + 1);
        line.push_span("…".dark_gray());
        break;
    }
    line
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
        if self.session.batch().is_some() && matches!(self.mode, Mode::Insert | Mode::Select | Mode::Think(_)) {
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
