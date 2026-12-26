//! Overlay index 1: session-ending confirmation prompt.
//!
//! Mirrors `fist`'s `ConfirmOverlay` with a prompt staged in [`STORE`] before
//! the overlay is enabled. Used while background tasks are in flight to guard
//! session-ending actions.

use matchmaker::{
    action::Action,
    config::{FrameSetting, OverlayLayoutSettings},
    ui::{Frame, Overlay, OverlayEffect, utils},
};
use matchmaker_partial::Apply;
use ratatui::{
    crossterm::event::{MouseButton, MouseEvent, MouseEventKind},
    layout::{Alignment, Position, Rect},
    text::{Line, Span, Text},
    widgets::{Clear, Paragraph},
};

use crate::{
    run::{
        action::{RunAction, overlay_fallback},
        bg_tasks,
        globals::STORE,
        mm_item::MMState,
    },
    view::RunItem,
};

/// Index of the confirmation overlay in [`matchmaker::PickOptions::overlays`].
pub const OVERLAY_INDEX: usize = 1;

/// One-shot bypass flag set when the user confirms a session-ending action
/// while background tasks are running.
#[derive(Debug, Clone, Copy)]
pub struct BgExitConfirmed;

pub struct ConfirmPrompt {
    pub prompt: Line<'static>,
    pub options: Vec<(&'static str, usize)>,
    pub option_handler: Box<dyn FnOnce(usize)>,
    pub content: Option<Text<'static>>,
    pub content_above: bool,
    pub title_in_border: bool,
    pub cursor: usize,
    pub scroll: u16,
}

impl ConfirmPrompt {
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor;
    }
}

impl Default for ConfirmPrompt {
    fn default() -> Self {
        Self {
            prompt: Line::from("Confirm?"),
            options: vec![("Yes", 0), ("No", 0)],
            option_handler: Box::new(|_| {}),
            content: None,
            content_above: false,
            title_in_border: true,
            cursor: 1,
            scroll: 0,
        }
    }
}

/// Stage a confirmation when `active_count() > 0` and return true; returns
/// false when no confirmation is needed (or the one-shot bypass is set).
/// `on_yes` re-dispatches the intercepted action after setting
/// [`BgExitConfirmed`]; `on_no` restores whatever the confirmation interrupted.
pub fn guard_bg_exit(on_yes: impl FnOnce() + 'static, on_no: impl FnOnce() + 'static) -> bool {
    if STORE::take::<BgExitConfirmed>().is_some() {
        return false;
    }
    let count = bg_tasks::active_count();
    if count == 0 {
        return false;
    }
    STORE::set(ConfirmPrompt {
        prompt: Line::from(format!("Quit with {count} task(s) running?")),
        options: vec![("Yes", 0), ("No", 0)],
        option_handler: Box::new(move |idx| {
            if idx == 0 {
                STORE::set(BgExitConfirmed);
                on_yes();
            } else {
                on_no();
            }
        }),
        content: None,
        content_above: false,
        title_in_border: false,
        cursor: 1, // default to No
        scroll: 0,
    });
    true
}

pub struct ConfirmOverlay {
    pub config: crate::run::mm_config::ConfirmConfig,
    pub prompt: ConfirmPrompt,
    pub area: Rect,
    button_rects: Vec<Rect>,
}

impl ConfirmOverlay {
    pub fn new(config: crate::run::mm_config::ConfirmConfig) -> Self {
        Self {
            config,
            prompt: ConfirmPrompt::default(),
            area: Rect::default(),
            button_rects: Vec::new(),
        }
    }

    fn frame(&self) -> FrameSetting {
        match &self.config.frame {
            Ok(frame) => frame.clone(),
            Err(partial) => {
                let mut full = FrameSetting::default();
                full.apply(partial.clone());
                full
            }
        }
    }

    fn content_frame(&self) -> &FrameSetting {
        &self.config.content_frame
    }

    fn accept(&mut self) -> OverlayEffect {
        let handler = std::mem::replace(
            &mut self.prompt.option_handler,
            ConfirmPrompt::default().option_handler,
        );
        handler(self.prompt.cursor());
        OverlayEffect::Disable
    }

    fn cancel(&mut self) -> OverlayEffect {
        let handler = std::mem::replace(
            &mut self.prompt.option_handler,
            ConfirmPrompt::default().option_handler,
        );
        handler(self.prompt.options.len().saturating_sub(1));
        OverlayEffect::Disable
    }
}

impl Overlay<RunAction, RunItem, ()> for ConfirmOverlay {
    fn on_enable(&mut self, _area: &Rect, _state: &mut MMState<'_>) {
        if let Some(prompt) = STORE::take::<ConfirmPrompt>() {
            self.prompt = prompt;
        } else {
            self.prompt = ConfirmPrompt::default();
        }
    }

    fn handle_input(&mut self, c: char, _state: &mut MMState<'_>) -> OverlayEffect {
        for (i, (name, trigger_idx)) in self.prompt.options.iter().enumerate() {
            if let Some(trigger_char) = name.chars().nth(*trigger_idx) {
                if trigger_char.eq_ignore_ascii_case(&c) {
                    self.prompt.set_cursor(i);
                    return self.accept();
                }
            }
        }
        OverlayEffect::None
    }

    fn handle_paste(&mut self, _content: &str, _state: &mut MMState<'_>) -> OverlayEffect {
        OverlayEffect::None
    }

    fn handle_action(
        &mut self,
        action: &Action<RunAction>,
        _state: &mut MMState<'_>,
    ) -> OverlayEffect {
        match action {
            Action::ForwardChar => {
                let next = (self.prompt.cursor() + 1) % self.prompt.options.len();
                self.prompt.set_cursor(next);
            }
            Action::BackwardChar => {
                let cur = self.prompt.cursor();
                let next = if cur == 0 {
                    self.prompt.options.len() - 1
                } else {
                    cur - 1
                };
                self.prompt.set_cursor(next);
            }
            Action::Up(n) => {
                self.prompt.scroll = self.prompt.scroll.saturating_sub(*n);
            }
            Action::Down(n) => {
                self.prompt.scroll = self.prompt.scroll.saturating_add(*n);
            }
            Action::HalfPageUp => {
                self.prompt.scroll = self.prompt.scroll.saturating_sub(5);
            }
            Action::HalfPageDown => {
                self.prompt.scroll = self.prompt.scroll.saturating_add(5);
            }
            Action::Custom(RunAction::Accept) => return self.accept(),
            Action::Quit(_) => return self.cancel(),
            _ => return overlay_fallback(action),
        }
        OverlayEffect::None
    }

    fn area(&mut self, ui_area: &Rect, layout: &OverlayLayoutSettings) {
        let frame = self.frame();
        let has_title = !self.prompt.title_in_border;
        let has_content = self.prompt.content.is_some();
        let title_h = has_title as u16;
        let min_content_h = if has_content {
            5 + self.content_frame().height()
        } else {
            0
        };

        let num_gaps = if has_title && has_content {
            2
        } else if has_title || has_content {
            1
        } else {
            0
        };

        let options_width = self
            .prompt
            .options
            .iter()
            .map(|(s, _)| s.len() as u16 + self.config.options_gap)
            .sum::<u16>();

        let width = 20
            .max(self.prompt.prompt.width() as u16)
            .max(options_width)
            .max(
                self.prompt
                    .content
                    .as_ref()
                    .map(|t| t.width() as u16)
                    .unwrap_or_default(),
            )
            .saturating_add(frame.width())
            .min(ui_area.width.saturating_sub(2) * 9 / 10);

        let options_h = options_width.div_ceil(ui_area.width);

        let height = if has_content {
            title_h + options_h + min_content_h + num_gaps + frame.height()
        } else {
            title_h + options_h + num_gaps + frame.height()
        };

        self.area = utils::default_area([width.into(), height.into()], layout, ui_area);
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, _state: &mut MMState<'_>) -> OverlayEffect {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let pos = Position::new(mouse.column, mouse.row);
                if let Some((idx, _)) = self
                    .button_rects
                    .iter()
                    .enumerate()
                    .find(|(_, rect)| rect.contains(pos))
                {
                    self.prompt.set_cursor(idx);
                    return self.accept();
                }
                OverlayEffect::None
            }
            MouseEventKind::ScrollUp => {
                self.prompt.scroll = self.prompt.scroll.saturating_sub(1);
                OverlayEffect::None
            }
            MouseEventKind::ScrollDown => {
                self.prompt.scroll = self.prompt.scroll.saturating_add(1);
                OverlayEffect::None
            }
            _ => OverlayEffect::None,
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = self.area;
        frame.render_widget(Clear, area);
        let confirm_frame = self.frame();
        let block = if !self.prompt.title_in_border {
            confirm_frame.as_block()
        } else {
            confirm_frame.as_block().title(self.prompt.prompt.clone())
        };
        let inner_area = block.inner(area);
        frame.render_widget(block, area);

        let has_title = !self.prompt.title_in_border;
        let has_content = self.prompt.content.is_some();
        let title_h = has_title as u16;
        let spacing = 1;
        let num_gaps = if has_title && has_content {
            2
        } else if has_title || has_content {
            1
        } else {
            0
        };

        let mut rows: Vec<Vec<(usize, &&str, &usize, u16)>> = vec![vec![]];
        let mut current_row_width = 0;
        let default_gap = 2;

        for (i, (name, trigger_idx)) in self.prompt.options.iter().enumerate() {
            let btn_width = name.len() as u16 + self.config.options_gap;

            if !rows.last().unwrap().is_empty()
                && current_row_width + default_gap + btn_width > inner_area.width
            {
                rows.push(vec![]);
                current_row_width = 0;
            }

            let gap = if rows.last().unwrap().is_empty() {
                0
            } else {
                default_gap
            };
            current_row_width += gap + btn_width;
            rows.last_mut()
                .unwrap()
                .push((i, name, trigger_idx, btn_width));
        }

        let options_h = rows.len() as u16;

        let content_h = inner_area
            .height
            .saturating_sub(title_h)
            .saturating_sub(options_h)
            .saturating_sub(num_gaps * spacing);

        let mut current_y = inner_area.y;

        if has_title {
            let title_area = Rect::new(inner_area.x, current_y, inner_area.width, 1);
            frame.render_widget(Paragraph::new(self.prompt.prompt.clone()), title_area);
            current_y += 1 + spacing;
        }

        let options_area_y = if self.prompt.content_above {
            inner_area.bottom().saturating_sub(options_h)
        } else {
            current_y
        };

        let mut option_lines: Vec<Line> = Vec::new();
        let final_alignment = if self.config.options_alignment == Alignment::Center {
            Alignment::Left
        } else {
            self.config.options_alignment
        };
        self.button_rects = vec![Rect::default(); self.prompt.options.len()];

        for row in rows {
            let mut line_spans = Vec::new();
            let num_buttons = row.len();

            let (gap_width, leading_gap) = if self.config.options_alignment == Alignment::Center {
                let total_btns_width: u16 = row.iter().map(|(.., w)| *w).sum();
                let gap =
                    (inner_area.width.saturating_sub(total_btns_width)) / (num_buttons as u16 + 1);
                (gap, gap)
            } else {
                (default_gap, 0)
            };

            let mut line_x = 0u16;
            if leading_gap > 0 {
                line_spans.push(Span::raw(" ".repeat(leading_gap as usize)));
                line_x += leading_gap;
            }

            let mut row_buttons = Vec::new();
            for (i, (idx, name, trigger_idx, _)) in row.into_iter().enumerate() {
                let is_last = i == num_buttons - 1;

                let style = if idx == self.prompt.cursor() {
                    ratatui::style::Style::default()
                        .bg(self.config.selected_bg)
                        .fg(self.config.selected_fg)
                } else {
                    ratatui::style::Style::default()
                        .bg(self.config.button_bg)
                        .fg(self.config.button_fg)
                };

                let start_x = line_x;
                for (char_idx, c) in name.chars().enumerate() {
                    let s = if char_idx == *trigger_idx {
                        style.add_modifier(self.config.hotkey_modifier)
                    } else {
                        style
                    };
                    line_spans.push(Span::styled(c.to_string(), s));
                    line_x += 1;
                }
                row_buttons.push((idx, start_x, name.len() as u16));

                if !is_last || self.config.options_alignment == Alignment::Center {
                    line_spans.push(Span::raw(" ".repeat(gap_width as usize)));
                    line_x += gap_width;
                }
            }

            let align_offset = match final_alignment {
                Alignment::Center => inner_area.width.saturating_sub(line_x) / 2,
                Alignment::Right => inner_area.width.saturating_sub(line_x),
                _ => 0,
            };
            let row_y = options_area_y + option_lines.len() as u16;
            for (idx, start_x, width) in row_buttons {
                self.button_rects[idx] =
                    Rect::new(inner_area.x + align_offset + start_x, row_y, width, 1);
            }
            option_lines.push(Line::from(line_spans));
        }

        let options_area = Rect::new(inner_area.x, options_area_y, inner_area.width, options_h);

        frame.render_widget(
            Paragraph::new(option_lines).alignment(final_alignment),
            options_area,
        );

        if let Some(content) = &self.prompt.content {
            let content_y = if self.prompt.content_above {
                current_y
            } else {
                options_area_y + options_h + spacing
            };

            let max_scroll = (content.height() as u16).saturating_sub(content_h);
            self.prompt.scroll = self.prompt.scroll.min(max_scroll);

            let content_area = Rect::new(inner_area.x, content_y, inner_area.width, content_h);
            frame.render_widget(
                Paragraph::new(content.clone())
                    .block(self.content_frame().as_block())
                    .scroll((self.prompt.scroll, 0)),
                content_area,
            );
        }
    }
}
