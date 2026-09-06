use crate::frontend::tui::hint::HintLevel;
use crate::frontend::tui::{Mode, Tui};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::prelude::{Line, Stylize, Text};
use ratatui::style::Style;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use shiomi::error::Error;
use shiomi::request::Message;
use shiomi::stream::StreamBody;

impl<F> Tui<F>
where
    F: Fn(Vec<Message>) -> Result<StreamBody, Error> + Send + Sync + 'static,
{
    pub fn render(&mut self, frame: &mut Frame) {
        let [title_area, chat_area, input_area, status_area] = frame.area().layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(7),
            Constraint::Length(1),
        ]));
        self.chat_area = chat_area;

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
            self.model_name.gray(),
            " ".into(),
            "via".gray(),
            " ".into(),
            self.provider_name.gray(),
        ]);

        let title = Block::new().title(app_name).title(mode).title(model_info.right_aligned());

        frame.render_widget(title, area);
    }

    fn render_chat(&self, frame: &mut Frame, area: Rect) {
        let message_num = self.messages.len();
        let messages: Vec<_> = self.messages.iter().map(|message| self.message_to_text(message)).collect();
        let mut all_lines = vec![];

        for (index, message) in messages.into_iter().enumerate() {
            let lines = message.lines;
            let line_num = lines.len();
            let selected = index == self.selected && self.mode == Mode::Select;
            let last = index == message_num - 1;

            for (line_index, line) in lines.into_iter().enumerate() {
                let is_tail = line_index == line_num - 1;

                let mut spans = vec![if selected && !is_tail {
                    if line_index > 0 { "▎>".light_blue() } else { "▎ ".light_blue() }
                } else {
                    "  ".into()
                }];

                if is_tail && last {
                    if self.streaming.is_some() {
                        spans.push(format!("{} is talking...", self.agent_name).gray());
                    } else if let Some(ref e) = self.error {
                        spans.push(format!("✗ {e}").red().bold());
                    }
                } else if !is_tail {
                    spans.extend(line.spans);
                }

                all_lines.push(Line::from(spans));
            }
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
            Mode::Insert => "Esc: [Select] · Enter: send · Shift-Enter: newline",
            Mode::Select => "i: [Insert] · Enter: edit message · r: retry · ↑↓: select · Ctrl+↑↓: scroll · q: quit",
            Mode::Edit(..) => "Esc: [Cancel] · Enter: send · Shift-Enter: newline",
        };

        let statistics = match self.mode {
            Mode::Insert => Line::from(format!("messages: {messages}, tokens: ~{tokens}")).gray(),
            Mode::Select => Line::from(format!("{} / {messages}", if messages == 0 { 0 } else { self.selected + 1 },)).gray(),
            Mode::Edit(..) => Line::from(format!("messages: {messages}, tokens: ~{tokens}")).gray(),
        };

        let status = Block::new()
            .title(Line::from(hotkey).gray().left_aligned())
            .title(statistics.right_aligned());

        frame.render_widget(status, area);
    }
}
