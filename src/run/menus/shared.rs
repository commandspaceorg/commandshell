//! Shared mouse/query/layout helpers for the right-click context menus.

use std::time::Instant;

use matchmaker::{
    action::Action as MMAction,
    config::{ResultsConfig, RowConnectionStyle},
    ui::{Constraint, Direction, Layout, OverlayEffect, QueryUI, Rect, ResultsUI},
};
use ratatui::{
    crossterm::event::{MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
};

use crate::run::{DOUBLE_CLICK_INTERVAL, action::RunAction};

pub(super) const MENU_COLUMNS: [&str; 1] = ["action"];

#[derive(Default)]
pub(super) struct MenuMouse {
    last_click: Option<(u16, u32, Instant)>,
}

pub(super) enum MenuMouseEvent {
    Effect(OverlayEffect),
    Accept,
}

impl MenuMouse {
    pub(super) fn reset(&mut self) {
        self.last_click = None;
    }

    pub(super) fn handle(
        &mut self,
        mouse: MouseEvent,
        area: Rect,
        input_area: Option<Rect>,
        results_area: Rect,
        query: Option<&mut QueryUI>,
        results: &mut ResultsUI,
        pass_through_right_outside: bool,
    ) -> MenuMouseEvent {
        let pos = Position::from((mouse.column, mouse.row));
        if !area.contains(pos) {
            let effect = if pass_through_right_outside
                && matches!(mouse.kind, MouseEventKind::Down(MouseButton::Right))
            {
                OverlayEffect::Passthrough
            } else {
                OverlayEffect::None
            };
            return MenuMouseEvent::Effect(effect);
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                results.cursor_prev();
            }
            MouseEventKind::ScrollDown => {
                results.cursor_next();
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let results_inner = results.config.frame.inner_of(results_area);
                if results_inner.contains(pos) {
                    let row = pos.y - results_inner.top();
                    if let Some(idx) = results.get_index_of_row(row) {
                        results.cursor_jump(idx);
                        let double =
                            self.last_click
                                .take()
                                .is_some_and(|(last_row, last_idx, at)| {
                                    last_row == row
                                        && last_idx == idx
                                        && at.elapsed() < DOUBLE_CLICK_INTERVAL
                                });
                        if double {
                            return MenuMouseEvent::Accept;
                        }
                        self.last_click = Some((row, idx, Instant::now()));
                    } else {
                        self.last_click = None;
                    }
                } else if let (Some(input), Some(query)) = (input_area, query)
                    && input.contains(pos)
                {
                    self.last_click = None;
                    let text_start_x = input.x + query.left();
                    if pos.x >= text_start_x {
                        query.set_at_visual_offset(pos.x - text_start_x);
                    } else {
                        query.set(None::<String>, 0);
                    }
                } else {
                    self.last_click = None;
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                return MenuMouseEvent::Effect(OverlayEffect::None);
            }
            MouseEventKind::Drag(_) | MouseEventKind::Up(_) => {
                return MenuMouseEvent::Effect(OverlayEffect::None);
            }
            _ => {}
        }
        MenuMouseEvent::Effect(OverlayEffect::None)
    }
}

pub(super) fn menu_results_config() -> ResultsConfig {
    ResultsConfig {
        min_width_from_cols: false,
        right_align_last: false,
        multi_prefix: String::new(),
        default_prefix: String::new(),
        row_connection: RowConnectionStyle::Full,
        ..Default::default()
    }
}

pub(super) fn menu_inner_chunks(query: &QueryUI, inner: Rect) -> [Rect; 2] {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(query.height()), Constraint::Fill(1)])
        .split(inner);
    [chunks[0], chunks[1]]
}

pub(super) fn edit_menu_action(query: &mut QueryUI, action: &MMAction<RunAction>) {
    match action {
        MMAction::ForwardChar => query.forward_char(),
        MMAction::BackwardChar => query.backward_char(),
        MMAction::ForwardWord => query.forward_word(),
        MMAction::BackwardWord => query.backward_word(),
        MMAction::DeleteChar => query.delete(),
        MMAction::DeleteWord => query.delete_word(),
        MMAction::DeleteLineStart => query.delete_line_start(),
        MMAction::DeleteLineEnd => query.delete_line_end(),
        MMAction::ClearQueryRight => query.delete_line_end(),
        MMAction::ClearQueryLeft => query.delete_line_start(),
        _ => {}
    }
}

pub(super) fn is_query_action(action: &MMAction<RunAction>) -> bool {
    matches!(
        action,
        MMAction::SetQuery(_)
            | MMAction::InsertQuery(_)
            | MMAction::ClearQuery
            | MMAction::DeleteChar
            | MMAction::DeleteWord
            | MMAction::DeleteLineStart
            | MMAction::DeleteLineEnd
            | MMAction::ClearQueryRight
            | MMAction::ClearQueryLeft
    )
}
