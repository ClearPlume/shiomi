use crate::frontend::session::Fly;
use crate::frontend::tui::hint::HintLevel;
use crate::frontend::tui::{Mode, Tui};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::prelude::{Line, Stylize, Text};
use ratatui::style::Style;
use ratatui::widgets::{Block, Paragraph, Wrap};

impl<F: Fly> Tui<F> {
    pub fn render(&mut self, frame: &mut Frame) {
        let [title_area, chat_area, input_area, status_area] = frame.area().layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(if self.command.is_some() { 8 } else { 7 }),
            Constraint::Length(1),
        ]));
        if self.chat_area != chat_area {
            self.chat_area = chat_area;
            if self.mode == Mode::Insert {
                self.bottom();
            } else {
                self.reveal();
            }
        }

        self.render_title(frame, title_area);

        if self.mode == Mode::Tools {
            self.render_tools(frame, chat_area.union(input_area));
        } else if let Mode::System(page) = &mut self.mode {
            page.render(frame, chat_area.union(input_area), self.hint.as_ref().map(|h| h.0.as_str()));
        } else if matches!(self.mode, Mode::Model(_) | Mode::Preset(_)) {
            self.render_selection(frame, chat_area.union(input_area));
        } else if let Mode::Think(index) = self.mode {
            let lines: Vec<_> = super::THINK
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let line = Line::from(format!(
                        "{} {:?}{}",
                        if i == index { "›" } else { " " },
                        r,
                        if *r == self.session.reasoning() { " ✓" } else { "" }
                    ));
                    if i == index { line.cyan() } else { line }
                })
                .collect();
            let block = Block::bordered()
                .title("推理等级")
                .title_bottom(self.hint.as_ref().map_or("", |h| h.0.as_str()));
            frame.render_widget(Paragraph::new(lines).block(block), chat_area.union(input_area));
        } else if let Mode::Edit(..) = self.mode {
            self.edit_chat(
                frame,
                Rect::new(chat_area.x, chat_area.y, chat_area.width, chat_area.height + input_area.height),
            );
        } else {
            self.render_chat(frame, chat_area);
            self.render_input(frame, input_area);
        }

        self.render_status(frame, status_area);
    }

    fn render_title(&self, frame: &mut Frame, area: Rect) {
        let app_name = Line::from(vec![
            "Shiomi".fg(super::SKY_BLUE).bold(),
            " ".into(),
            "—".gray(),
            " ".into(),
            "潮見".gray(),
        ]);

        let state = if self.session.aborted() {
            "正在中止".into()
        } else if let Some(batch) = self.session.batch() {
            let count = batch.items.iter().filter(|i| batch.pending(i)).count();
            if count == 0 {
                "等待提交".into()
            } else {
                format!("待审批 {count}")
            }
        } else if let Some((pos, total)) = self.progress {
            format!("执行中 {pos}/{total}")
        } else if self.session.busy() {
            "生成中".into()
        } else {
            String::new()
        };
        let lock = if matches!(self.mode, Mode::Tools | Mode::System(_)) && (self.session.busy() || self.session.read_only()) {
            " 只读"
        } else {
            ""
        };
        let mode = format!("{}{lock} {state}", self.mode).trim_end().to_owned();
        let mode = Line::from(vec!["[".into(), mode.cyan().bold(), "]".into()]);

        let reasoning = self.session.reasoning();
        let model_info = if let Some(binding) = &self.session.program().binding {
            Line::from(format!("{} via {} · {reasoning:?}", binding.model, binding.provider).gray())
        } else {
            Line::from(vec!["未选择模型".yellow(), format!(" · {reasoning:?}").gray()])
        };

        let title = if app_name.width() + mode.width() + model_info.width() + 2 <= usize::from(area.width) {
            Block::new().title(app_name).title(mode).title(model_info.right_aligned())
        } else if mode.width() + model_info.width() < usize::from(area.width) {
            Block::new().title(mode).title(model_info.right_aligned())
        } else {
            Block::new().title(mode)
        };

        frame.render_widget(title, area);
    }

    fn render_chat(&self, frame: &mut Frame, area: Rect) {
        if self.messages.is_empty() {
            let mut lines = self.startup.clone();
            if let Some(reason) = self.session.model_issue() {
                lines.insert(0, Line::from(format!("未选择模型 · {reason}").yellow()));
            }
            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
            return;
        }
        let mut all_lines = vec![];
        let message_num = self.messages.len();

        for index in 0..message_num {
            let message_lines = self.message_to_lines(index);
            all_lines.extend(message_lines);
        }

        let chat = Paragraph::new(Text::from(all_lines))
            .wrap(Wrap { trim: false })
            .scroll((self.scroll_offset, 0));
        frame.render_widget(chat, area);
    }

    fn edit_chat(&self, frame: &mut Frame, area: Rect) {
        let Mode::Edit(ref editing) = self.mode else {
            return;
        };

        frame.render_widget(editing, area);
    }

    fn render_input(&mut self, frame: &mut Frame, area: Rect) {
        if let Mode::Note(editor) = &self.mode {
            frame.render_widget(editor, area);
            return;
        }
        let environment = self.session.environment();
        let mut block = Block::bordered();
        if environment.cwd != environment.home {
            block = block.title(Line::from(format!(" 工作目录 {} ", environment.cwd.display())).cyan());
        }
        if self.mode == Mode::Insert
            && let Some(command) = &self.command
        {
            let mut lines = vec![Line::from(command.as_str())];
            for (i, (name, label)) in super::commands(command).enumerate() {
                lines.push(if i == self.command_index {
                    Line::from(format!("› {name}  {label}")).cyan()
                } else {
                    Line::from(format!("  {name}  {label}"))
                });
            }
            if let Some((message, HintLevel::Error, _)) = &self.hint {
                block = block.title_bottom(message.clone()).border_style(Style::new().red());
            }
            frame.render_widget(Paragraph::new(lines).block(block), area);
            return;
        }
        if let Some((message, level, _)) = &self.hint {
            block = block.title_bottom(message.clone());
            block = match level {
                HintLevel::Info => block.border_style(Style::new().dark_gray()),
                HintLevel::Warn => block.border_style(Style::new().yellow()),
                HintLevel::Error => block.border_style(Style::new().red()),
            };
        }

        if self.mode == Mode::Approve {
            let message = self
                .hint
                .as_ref()
                .map_or("Tab / Shift+Tab 切换调用 · ↑↓ 浏览 · Ctrl+↑↓ 滚动 · Space 展开", |h| h.0.as_str());
            frame.render_widget(Paragraph::new(message).block(Block::bordered().title("批量审批")), area);
        } else {
            self.textarea.set_block(block);
            frame.render_widget(&self.textarea, area);
        }
    }

    fn render_status(&self, frame: &mut Frame, area: Rect) {
        let messages = self.messages.len();
        let tokens = self.estimate_tokens();

        let hotkey = match self.mode {
            Mode::System(ref page) if page.preview.is_some() => "Esc 返回列表 · ↑↓ 滚动 · Home/End 首尾",
            Mode::System(_) if self.session.busy() => "Esc 返回 · ↑↓ 选择 · Enter 查看 · r 刷新 · Ctrl+G 中止",
            Mode::System(_) if self.session.read_only() => "Esc 返回 · ↑↓ 选择 · Enter 查看 · r 刷新",
            Mode::System(_) => "Esc 返回 · ↑↓ 选择 · Enter 查看 · e 启用/禁用 · Ctrl+↑↓ 排序 · r 刷新",
            Mode::Think(_) => "Esc 返回 · ↑↓ 选择 · Enter 确认",
            Mode::Tools if self.session.busy() => "Esc 返回 · ↑↓ 浏览 · Ctrl+G 中止",
            Mode::Tools if self.session.read_only() => "Esc 返回 · ↑↓ 浏览",
            Mode::Tools => "Esc 返回 · ↑↓ 选择 · e 启用/禁用 · g 全局策略 · s 会话策略",
            Mode::Approve => "1 允许 2 拒绝 0 清除 n 附言 p 会话策略 Enter 提交 Ctrl+G 中止",
            Mode::Note(_) => "Enter 保存附言 · Esc 取消 · Shift+Enter 换行 · Ctrl+G 中止",
            Mode::Model(_) | Mode::Preset(_) => "",
            Mode::Insert
                if self
                    .command
                    .as_deref()
                    .and_then(super::command_args)
                    .is_some_and(|(name, _)| name == "/think") =>
            {
                "default / none / low / medium / max · Enter 确认 · Esc 取消"
            }
            Mode::Insert if self.command.as_deref().and_then(super::command_args).is_some() => "Enter 选择预设 · Esc 取消",
            Mode::Insert if self.command.is_some() => "↑↓ 选择 · Enter/Tab 打开 · Esc 取消",
            Mode::Insert if self.session.busy() => "Ctrl+G 中止 · Esc 浏览 · /tools · /system",
            Mode::Select if self.session.busy() => "Ctrl+G 中止 · e 环境 · Space 展开 · ↑↓ 浏览 · i 输入 · q 退出",
            _ if self.session.read_only() => "Read only · Esc: select · e: environment · Space: expand · q: quit",
            Mode::Insert => "Esc 选择 · Enter 发送 · Shift+Enter 换行 · / 命令",
            Mode::Select => "i 输入 · Enter 编辑 · r 重试 · e 环境 · Space 展开 · ↑↓ 选择 · Ctrl+↑↓ 滚动 · q 退出",
            Mode::Edit(..) => "Esc: [Cancel] · Enter: save · Shift-Enter: newline",
        };

        let statistics = match self.mode {
            Mode::Think(_) | Mode::Model(_) | Mode::Preset(_) | Mode::System(_) | Mode::Tools | Mode::Approve | Mode::Note(_) => Line::default(),
            Mode::Insert => Line::from(format!("rows: {messages}, tokens: ~{tokens}")).gray(),
            Mode::Select => Line::from(format!("{} / {messages}", if messages == 0 { 0 } else { self.selected + 1 },)).gray(),
            Mode::Edit(..) => Line::from(format!("rows: {messages}, tokens: ~{tokens}")).gray(),
        };

        let statistics = if statistics.width() + Line::from(hotkey).width() + 1 > area.width as usize {
            Line::default()
        } else {
            statistics
        };
        let status = Block::new()
            .title(Line::from(hotkey).gray().left_aligned())
            .title(statistics.right_aligned());

        frame.render_widget(status, area);
    }
}
