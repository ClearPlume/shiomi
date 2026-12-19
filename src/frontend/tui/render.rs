use crate::frontend::session::Fly;
use crate::frontend::tui::hint::HintLevel;
use crate::frontend::tui::{Mode, Tui};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::prelude::{Line, Stylize, Text};
use ratatui::style::Style;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

impl<F: Fly> Tui<F> {
    pub fn render(&mut self, frame: &mut Frame) {
        let [title_area, chat_area, input_area, status_area] = frame.area().layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(7),
            Constraint::Length(1),
        ]));
        if self.chat_area != chat_area {
            self.chat_area = chat_area;
            self.bottom();
        }

        self.render_title(frame, title_area);

        if let Mode::Edit(..) = self.mode {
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
        let app_name = Line::from(vec!["Shiomi".blue().bold(), " ".into(), "—".gray(), " ".into(), "潮見".gray()]);

        let mode = self.mode.to_string();
        let mode = Line::from(vec!["[".into(), mode.cyan().bold(), "]".into()]);

        let model_info = Line::from(vec![
            self.session.program().binding.model.as_str().gray(),
            " ".into(),
            "via".gray(),
            " ".into(),
            self.session.program().binding.provider.as_str().gray(),
        ]);

        let title = Block::new().title(app_name).title(mode).title(model_info.right_aligned());

        frame.render_widget(title, area);
    }

    fn render_chat(&self, frame: &mut Frame, area: Rect) {
        let mut all_lines = vec![];
        let message_num = self.messages.len();

        for (index, message) in self.messages.iter().enumerate() {
            let message_lines = self.message_to_lines(message, index == self.selected, index == message_num - 1);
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
        if let Some((message, level, _)) = &self.hint {
            let block = Block::new().borders(Borders::ALL).title_bottom(message.clone());

            let block = match level {
                HintLevel::Info => block.border_style(Style::new().dark_gray()),
                HintLevel::Warn => block.border_style(Style::new().yellow()),
                HintLevel::Error => block.border_style(Style::new().red()),
            };
            self.textarea.set_block(block);
        } else {
            self.textarea.set_block(Block::new().borders(Borders::ALL));
        }

        frame.render_widget(&self.textarea, area);
    }

    fn render_status(&self, frame: &mut Frame, area: Rect) {
        let messages = self.messages.len();
        let tokens = self.estimate_tokens();

        let hotkey = match self.mode {
            _ if self.session.busy() => "Ctrl+G: abort",
            _ if self.session.read_only() => "Read only · Esc: select · q: quit",
            Mode::Insert => "Esc: [Select] · Enter: send · Shift-Enter: newline",
            Mode::Select => "i: [Insert] · Enter: edit message · r: retry · ↑↓: select · Ctrl+↑↓: scroll · q: quit",
            Mode::Edit(..) => "Esc: [Cancel] · Enter: save · Shift-Enter: newline",
        };

        let statistics = match self.mode {
            Mode::Insert => Line::from(format!("rows: {messages}, tokens: ~{tokens}")).gray(),
            Mode::Select => Line::from(format!("{} / {messages}", if messages == 0 { 0 } else { self.selected + 1 },)).gray(),
            Mode::Edit(..) => Line::from(format!("rows: {messages}, tokens: ~{tokens}")).gray(),
        };

        let status = Block::new()
            .title(Line::from(hotkey).gray().left_aligned())
            .title(statistics.right_aligned());

        frame.render_widget(status, area);
    }
}
