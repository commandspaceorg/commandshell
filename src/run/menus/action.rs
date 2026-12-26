//! Action context menu overlay.

use std::borrow::Cow;

use matchmaker::{
    Selector,
    action::Action as MMAction,
    config::{CursorSetting, FrameSetting, OverlayLayoutSettings, QueryConfig},
    matcher::matcher,
    nucleo::{ColumnIndexable, Injector, Worker},
    ui::{Frame, Overlay, OverlayEffect, QueryUI, Rect, ResultsUI, SizeHint, utils},
};
use ratatui::{
    crossterm::event::MouseEvent,
    widgets::{Clear, Paragraph, Wrap},
};

use super::shared::{
    MENU_COLUMNS, MenuMouse, MenuMouseEvent, edit_menu_action, is_query_action, menu_inner_chunks,
    menu_results_config,
};
use crate::{
    alias::AliasOverrides,
    cli::paths,
    run::{
        action::{
            RunAction, action_target, cmd_target, detach_item, overlay_fallback, toggle_split_item,
        },
        globals::GLOBAL,
        help,
        labels::{accept_label, alternate_label},
        mm_item::MMState,
    },
    view::{RunItem, RunKind},
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActionMenuCommand {
    Accept,
    Alternate,
    Detach,
    EditAlias,
    ToggleSplit,
    Hide,
    Unhide,
    RevealAll,
    PageUsage,
}

#[derive(Debug, Clone)]
struct MenuEntry {
    label: String,
    command: ActionMenuCommand,
}

impl MenuEntry {
    fn new(label: impl Into<String>, command: ActionMenuCommand) -> Self {
        Self {
            label: label.into(),
            command,
        }
    }
}

impl ColumnIndexable for MenuEntry {
    fn get_str(&self, i: usize) -> Cow<'_, str> {
        match i {
            0 => Cow::Borrowed(self.label.as_str()),
            _ => Cow::Borrowed(""),
        }
    }
}

fn has_hidden_actions() -> bool {
    AliasOverrides::load(&paths::aliases_path())
        .map(|overrides| overrides.any_hidden())
        .unwrap_or(false)
}

fn is_action_item(item: &RunItem) -> bool {
    matches!(
        item.kind,
        RunKind::Cmd(_) | RunKind::AllCmd { .. } | RunKind::Link(_)
    ) && action_target(item).is_some()
}

fn build_action_entries(target: Option<&RunItem>) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    if let Some(target) = target {
        let cmd_ctx = cmd_target(target);
        let primary = if matches!(target.kind, RunKind::View { .. } | RunKind::AllView { .. }) {
            "Enter"
        } else if let Some((cmd, _, _)) = &cmd_ctx {
            accept_label(&cmd.run)
        } else {
            "Run"
        };
        let alternate = cmd_ctx
            .as_ref()
            .map(|(cmd, _, _)| alternate_label(&cmd.run));
        let return_first = primary == "Run and exit" && alternate == Some("Run and return");
        if return_first {
            if let Some(label) = alternate {
                entries.push(MenuEntry::new(label, ActionMenuCommand::Alternate));
            }
            entries.push(MenuEntry::new(primary, ActionMenuCommand::Accept));
        } else {
            entries.push(MenuEntry::new(primary, ActionMenuCommand::Accept));
            if let Some(label) = alternate {
                entries.push(MenuEntry::new(label, ActionMenuCommand::Alternate));
            }
        }
        if cmd_ctx.is_some() {
            entries.push(MenuEntry::new("Detach", ActionMenuCommand::Detach));
        }
        if is_action_item(target) {
            entries.push(MenuEntry::new("Edit alias", ActionMenuCommand::EditAlias));
        }
        if cmd_ctx.is_some() {
            entries.push(MenuEntry::new(
                "Toggle split",
                ActionMenuCommand::ToggleSplit,
            ));
        }
        if is_action_item(target) {
            if target.hidden {
                entries.push(MenuEntry::new("Unhide", ActionMenuCommand::Unhide));
            } else {
                entries.push(MenuEntry::new("Hide", ActionMenuCommand::Hide));
            }
        }
        if has_hidden_actions() && !GLOBAL::show_hidden() {
            entries.push(MenuEntry::new("Reveal all", ActionMenuCommand::RevealAll));
        }
        if let Some((cmd, _, _)) = &cmd_ctx {
            if !cmd.help.is_none() {
                entries.push(MenuEntry::new("Page usage", ActionMenuCommand::PageUsage));
            }
        }
    }
    entries
}

pub struct ActionMenuOverlay {
    frame: FrameSetting,
    query: QueryUI,
    results: ResultsUI,
    worker: Option<Worker<MenuEntry, ()>>,
    selector: Selector,
    entries: Vec<MenuEntry>,
    target: Option<RunItem>,
    mouse: MenuMouse,
    area: Rect,
    query_dirty: bool,
}

impl ActionMenuOverlay {
    pub fn new(mut frame: FrameSetting, query: QueryConfig) -> Self {
        frame.title = "Actions".to_string();
        Self {
            frame,
            query: QueryUI::new(query),
            results: ResultsUI::new(menu_results_config()),
            worker: None,
            selector: Selector::new(),
            entries: Vec::new(),
            target: None,
            mouse: MenuMouse::default(),
            area: Rect::default(),
            query_dirty: true,
        }
    }

    fn make_worker() -> Worker<MenuEntry, ()> {
        let mut worker = Worker::new_indexable(MENU_COLUMNS, None);
        worker.set_stability(u32::MAX);
        worker
    }

    fn rebuild_worker(&mut self) {
        let first_init = self.worker.is_none();
        let mut worker = Self::make_worker();
        let _ = worker.injector().extend(self.entries.iter().cloned());
        if first_init {
            self.results.init(&mut worker);
        }
        self.results.invalidate_widths();
        self.results.cursor_jump(0);
        self.worker = Some(worker);
        self.query_dirty = true;
        self.results.set_dirty();
    }

    fn activate_current(&mut self, state: &mut MMState<'_>) -> OverlayEffect {
        let Some((_, entry)) = self
            .worker
            .as_ref()
            .and_then(|worker| worker.get_nth_indexed(self.results.index()))
        else {
            return OverlayEffect::None;
        };
        let command = entry.command.clone();
        let target = self.target.clone();
        match (command, target) {
            (ActionMenuCommand::RevealAll, _) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::UnhideAll));
                OverlayEffect::Disable
            }
            (_, None) => OverlayEffect::Disable,
            (ActionMenuCommand::Accept, Some(_)) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::Accept));
                OverlayEffect::Disable
            }
            (ActionMenuCommand::Alternate, Some(_)) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::AlternateExecute));
                OverlayEffect::Disable
            }
            (ActionMenuCommand::Detach, Some(target)) => {
                detach_item(&target);
                OverlayEffect::Disable
            }
            (ActionMenuCommand::EditAlias, Some(_)) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::Alias));
                OverlayEffect::Disable
            }
            (ActionMenuCommand::ToggleSplit, Some(target)) => {
                toggle_split_item(&target);
                OverlayEffect::Disable
            }
            (ActionMenuCommand::Hide, Some(_)) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::HideAction));
                OverlayEffect::Disable
            }
            (ActionMenuCommand::Unhide, Some(_)) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::UnhideAction));
                OverlayEffect::Disable
            }
            (ActionMenuCommand::PageUsage, Some(target)) => {
                if let Some((cmd, name, view)) = cmd_target(&target) {
                    help::request_action(&cmd, &name, &view, state);
                }
                OverlayEffect::Disable
            }
        }
    }
}

impl Overlay<RunAction, RunItem, ()> for ActionMenuOverlay {
    fn on_enable(&mut self, _area: &Rect, state: &mut MMState<'_>) {
        self.query.clear();
        self.mouse.reset();
        self.target = state.current_raw().cloned();
        self.entries = build_action_entries(self.target.as_ref());
        self.worker = None;
        self.rebuild_worker();
    }

    fn on_disable(&mut self) {
        self.query.clear();
        self.worker = None;
        self.entries.clear();
        self.target = None;
        self.mouse.reset();
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, state: &mut MMState<'_>) -> OverlayEffect {
        let inner = self.frame.inner_of(self.area);
        let [input, results] = menu_inner_chunks(&self.query, inner);
        match self.mouse.handle(
            mouse,
            self.area,
            Some(input),
            results,
            Some(&mut self.query),
            &mut self.results,
            false,
        ) {
            MenuMouseEvent::Effect(effect) => effect,
            MenuMouseEvent::Accept => self.activate_current(state),
        }
    }

    fn handle_input(&mut self, c: char, _state: &mut MMState<'_>) -> OverlayEffect {
        self.query.push_char(c);
        self.query_dirty = true;
        self.results.set_dirty();
        OverlayEffect::None
    }

    fn handle_paste(&mut self, content: &str, _state: &mut MMState<'_>) -> OverlayEffect {
        self.query.insert_str(content);
        self.query_dirty = true;
        self.results.set_dirty();
        OverlayEffect::None
    }

    fn handle_action(
        &mut self,
        action: &MMAction<RunAction>,
        state: &mut MMState<'_>,
    ) -> OverlayEffect {
        match action {
            MMAction::Up(n) => {
                for _ in 0..*n {
                    self.results.cursor_prev();
                }
                return OverlayEffect::None;
            }
            MMAction::Down(n) => {
                for _ in 0..*n {
                    self.results.cursor_next();
                }
                return OverlayEffect::None;
            }
            MMAction::Custom(RunAction::Accept) => return self.activate_current(state),
            MMAction::Quit(_) | MMAction::Custom(RunAction::ActionMenu) => {
                return OverlayEffect::Disable;
            }
            MMAction::ClearQuery => self.query.clear(),
            _ => {
                if !is_query_action(action) {
                    return overlay_fallback(action);
                }
                edit_menu_action(&mut self.query, action);
            }
        }
        if is_query_action(action) {
            self.query_dirty = true;
            self.results.set_dirty();
        }
        OverlayEffect::None
    }

    fn area(&mut self, ui_area: &Rect, layout: &OverlayLayoutSettings) {
        let rows = self.entries.len().max(1) as u16;
        let height = (rows + self.query.height() + self.frame.height())
            .min(ui_area.height.saturating_sub(2));
        let width = 52u16.min(ui_area.width.saturating_sub(2));
        self.area = utils::default_area(
            [
                SizeHint {
                    adaptive_percentage: &[],
                    min: width,
                    max: width,
                },
                SizeHint {
                    adaptive_percentage: &[],
                    min: height,
                    max: height,
                },
            ],
            layout,
            ui_area,
        );
        let inner = self.frame.inner_of(self.area);
        let [input, results] = menu_inner_chunks(&self.query, inner);
        self.query.update_width(input.width);
        let old = (self.results.width(), self.results.height());
        self.results.update_dimensions(results, None);
        if (self.results.width(), self.results.height()) != old {
            self.results.invalidate_widths();
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        frame.render_widget(Clear, self.area);
        frame.render_widget(self.frame.as_block(), self.area);
        let inner = self.frame.inner_of(self.area);
        let [input, results] = menu_inner_chunks(&self.query, inner);
        let p = self.query.cursor_offset(&input);
        if let CursorSetting::Default = self.query.config.cursor {
            frame.set_cursor_position(p);
        }
        frame.render_widget(self.query.make_input(), input);

        if self.entries.is_empty() {
            frame.render_widget(
                Paragraph::new("No actions available")
                    .alignment(ratatui::layout::Alignment::Center)
                    .wrap(Wrap { trim: true }),
                results,
            );
            return;
        }

        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        if self.query_dirty {
            worker.find(&self.query.input());
            self.query_dirty = false;
        }
        let cursor_byte = self.query.byte_index(self.query.cursor() as usize);
        self.results
            .update_active_column(worker.query.active_column_index(cursor_byte));
        self.results
            .update_table(worker, &self.selector, &mut matcher());
        self.results.render(frame, results, None);
    }
}
