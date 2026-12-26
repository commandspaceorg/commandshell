//! Preview lens context menu overlay.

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
    preview::PreviewLens,
    run::{
        action::{RunAction, cmd_target, overlay_fallback},
        globals::GLOBAL,
        help,
        mm_item::MMState,
        preview, source,
    },
    view::RunItem,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreviewMenuCommand {
    Lens(PreviewLens),
    ToggleWrap,
    HidePreview,
    PageUsage,
    PageSource,
}

#[derive(Debug, Clone)]
struct PreviewMenuEntry {
    label: String,
    checked: bool,
    checkbox: bool,
    command: PreviewMenuCommand,
}

impl PreviewMenuEntry {
    fn action(label: impl Into<String>, command: PreviewMenuCommand) -> Self {
        Self {
            label: label.into(),
            checked: false,
            checkbox: false,
            command,
        }
    }

    fn lens(label: &str, lens: PreviewLens, checked: bool) -> Self {
        Self {
            label: label.to_string(),
            checked,
            checkbox: true,
            command: PreviewMenuCommand::Lens(lens),
        }
    }
}

impl ColumnIndexable for PreviewMenuEntry {
    fn get_str(&self, i: usize) -> Cow<'_, str> {
        match i {
            0 if self.checkbox => Cow::Owned(format!(
                "[{}] {}",
                if self.checked { 'x' } else { ' ' },
                self.label
            )),
            0 => Cow::Borrowed(self.label.as_str()),
            _ => Cow::Borrowed(""),
        }
    }
}

const PREVIEW_LENSES: [(PreviewLens, &str); 4] = [
    (PreviewLens::Summary, "Summary"),
    (PreviewLens::Metadata, "Metadata"),
    (PreviewLens::Usage, "Usage"),
    (PreviewLens::Source, "Source"),
];

fn build_preview_entries(target: Option<&RunItem>) -> Vec<PreviewMenuEntry> {
    let mut entries = Vec::new();
    if let Some(target) = target {
        let available = preview::available_lenses(target);
        for (lens, label) in PREVIEW_LENSES {
            if available.contains(&lens) {
                entries.push(PreviewMenuEntry::lens(
                    label,
                    lens,
                    GLOBAL::get_preview_lens() == lens,
                ));
            }
        }
    }
    entries.push(PreviewMenuEntry::action(
        "Toggle wrap",
        PreviewMenuCommand::ToggleWrap,
    ));
    entries.push(PreviewMenuEntry::action(
        "Hide preview",
        PreviewMenuCommand::HidePreview,
    ));
    if let Some((cmd, _, _)) = target.and_then(cmd_target) {
        if !cmd.help.is_none() {
            entries.push(PreviewMenuEntry::action(
                "Page usage",
                PreviewMenuCommand::PageUsage,
            ));
        }
        if source::inspectable_source(&cmd).is_some() {
            entries.push(PreviewMenuEntry::action(
                "Page source",
                PreviewMenuCommand::PageSource,
            ));
        }
    }
    entries
}

fn refresh_preview_checkboxes(entries: &mut [PreviewMenuEntry]) -> bool {
    let lens = GLOBAL::get_preview_lens();
    let mut changed = false;
    for entry in entries {
        if let PreviewMenuCommand::Lens(entry_lens) = entry.command {
            let checked = entry_lens == lens;
            if entry.checked != checked {
                entry.checked = checked;
                changed = true;
            }
        }
    }
    changed
}

pub struct PreviewMenuOverlay {
    frame: FrameSetting,
    query: QueryUI,
    results: ResultsUI,
    worker: Option<Worker<PreviewMenuEntry, ()>>,
    selector: Selector,
    entries: Vec<PreviewMenuEntry>,
    target: Option<RunItem>,
    mouse: MenuMouse,
    area: Rect,
    query_dirty: bool,
}

impl PreviewMenuOverlay {
    pub fn new(mut frame: FrameSetting, query: QueryConfig) -> Self {
        frame.title = "Preview".to_string();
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

    fn make_worker() -> Worker<PreviewMenuEntry, ()> {
        let mut worker = Worker::new_indexable(MENU_COLUMNS, None);
        worker.set_stability(1);
        worker
    }

    fn rebuild_worker(&mut self, preserve_cursor: bool) {
        let cursor = if preserve_cursor {
            self.results.index()
        } else {
            0
        };
        let first_init = self.worker.is_none();
        let mut worker = Self::make_worker();
        let _ = worker.injector().extend(self.entries.iter().cloned());
        if first_init {
            self.results.init(&mut worker);
        }
        self.results.invalidate_widths();
        self.results.cursor_jump(cursor);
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
        match command {
            PreviewMenuCommand::Lens(lens) => {
                GLOBAL::send_action(MMAction::Custom(RunAction::SetPreviewMode(lens)));
                OverlayEffect::None
            }
            PreviewMenuCommand::ToggleWrap => {
                GLOBAL::send_action(MMAction::TogglePreviewWrap);
                OverlayEffect::None
            }
            PreviewMenuCommand::HidePreview => {
                GLOBAL::send_action(MMAction::SwitchPreview(None));
                OverlayEffect::Disable
            }
            PreviewMenuCommand::PageUsage => {
                if let Some(target) = self.target.clone()
                    && let Some((cmd, name, view)) = cmd_target(&target)
                {
                    help::request_action(&cmd, &name, &view, state);
                }
                OverlayEffect::Disable
            }
            PreviewMenuCommand::PageSource => {
                if let Some(target) = self.target.clone()
                    && let Some((cmd, _, _)) = cmd_target(&target)
                {
                    source::request_source(&cmd, state);
                }
                OverlayEffect::Disable
            }
        }
    }
}

impl Overlay<RunAction, RunItem, ()> for PreviewMenuOverlay {
    fn on_enable(&mut self, _area: &Rect, state: &mut MMState<'_>) {
        self.query.clear();
        self.mouse.reset();
        self.target = state.current_raw().cloned();
        self.entries = build_preview_entries(self.target.as_ref());
        self.worker = None;
        self.rebuild_worker(false);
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
            true,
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
            MMAction::Quit(_) | MMAction::Custom(RunAction::PreviewMenu) => {
                return OverlayEffect::Disable;
            }
            MMAction::Custom(RunAction::SetPreviewMode(_)) | MMAction::TogglePreviewWrap => {
                return OverlayEffect::Passthrough;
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
        let width = 46u16.min(ui_area.width.saturating_sub(2));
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
                Paragraph::new("No preview options")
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

    fn post_render(&mut self, _state: &mut MMState<'_>) {
        if refresh_preview_checkboxes(&mut self.entries) {
            self.rebuild_worker(true);
        }
    }
}
