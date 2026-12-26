//! Inline input bar for actions marked [`RunOpts::prompt`].
//!
//! Activating such an action leaves the picker open and enables this overlay:
//! it collects the action's arguments and finishes the pick when submitted.
//! `alt-h` pages the action's help.
//!
//! [`RunOpts::prompt`]: crate::compile::opts::RunOpts::prompt

use matchmaker::{
    action::Action,
    config::{InteractionRegionSetting, OverlayLayoutSettings, RowConnectionStyle},
    ui::{Frame, Overlay, OverlayEffect, QueryUI, Rect, SizeHint, utils::default_area},
    utils::Percentage,
};

use cba::bath::collapse_tilde;
use ratatui::{
    crossterm::event::{MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::Clear,
};
use std::path::Path;

use crate::{
    alias::AliasOverrides,
    cli::paths,
    compile::{actions::StoredPath, opts::ExecMode},
    execute::{ExitCmd, PromptArgs},
    run::{
        action::{RunAction, dispatch, refresh_pane},
        bg_tasks, confirm,
        globals::{GLOBAL, PendingAlias, PendingInput, PreserveInputBar, STORE},
        help,
        labels::submit_label,
        mm_config::InputBarConfig,
        mm_item::MMState,
        source,
    },
    view::RunItem,
};

/// Index of the input bar in [`matchmaker::PickOptions::overlays`].
pub const OVERLAY_INDEX: usize = 0;

/// Opens at a large, viewport-adaptive width.
const WIDTH_HINT: SizeHint = SizeHint {
    adaptive_percentage: &[(40, Percentage::new(95)), (150, Percentage::new(55))],
    min: 30,
    max: 120,
};

pub struct InputBar {
    input: QueryUI,
    prompt_template: String,
    separator: Option<char>,
    max_cmd_words: usize,
    allow_double_flip: bool,
    area: Rect,
    saved_footer_interactions: Option<Vec<InteractionRegionSetting>>,
}

/// Show the bar for the pending action.
pub fn open() {
    GLOBAL::send_action(Action::Overlay(OVERLAY_INDEX));
}

/// Show the bar for the pending alias edit.
pub fn open_alias() {
    GLOBAL::send_action(Action::Overlay(OVERLAY_INDEX));
}

impl InputBar {
    pub fn new(config: InputBarConfig) -> Self {
        Self {
            input: QueryUI::new(config.query_config()),
            prompt_template: config.prompt,
            separator: config.separator,
            max_cmd_words: config.max_cmd_words,
            allow_double_flip: config.allow_double_flip,
            area: Rect::default(),
            saved_footer_interactions: None,
        }
    }

    /// Submit the bar's contents for the pending accept. Returns whether the
    /// overlay should be disabled; a background-task quit confirmation keeps it
    /// open underneath while the confirm prompt is shown.
    ///
    /// `alternate_submit` (`Shift+Enter`) submits the opposite prompt mode.
    fn submit(&mut self, state: &mut MMState<'_>, alternate_submit: bool) -> bool {
        let raw = self.input.input();

        if alternate_submit && STORE::get::<PendingAlias>().is_some() {
            return false;
        }
        if let Some(pending) = STORE::take::<PendingAlias>() {
            self.input.clear();
            self.restore_footer(state);
            Self::apply_alias(&paths::aliases_path(), pending, &raw, state);
            return true;
        }

        let Some(mut pending) = STORE::get::<PendingInput>() else {
            self.input.clear();
            self.restore_footer(state);
            return true;
        };

        if alternate_submit {
            if pending.alternate && pending.opened_via_alternate && !self.allow_double_flip {
                bg_tasks::error_toast("unsupported");
                return false;
            }
            pending.alternate = !pending.alternate;
        }
        let plan = pending.submit_plan();

        if plan.quit {
            let preserved = pending.clone();
            if confirm::guard_bg_exit(
                move || {
                    STORE::set(preserved);
                    reopen_preserved();
                    GLOBAL::send_action(Action::Custom(RunAction::Accept));
                },
                reopen_preserved,
            ) {
                self.restore_footer(state);
                GLOBAL::send_action(Action::Overlay(confirm::OVERLAY_INDEX));
                return false;
            }
        }

        self.input.clear();
        self.restore_footer(state);
        STORE::take::<PendingInput>();

        let args = prompt_args(&pending, &raw);
        let mut cmd = pending.cmd.clone();
        if plan.force_keepalive {
            cmd.run.exec_mode = ExecMode::KeepAlive;
        }
        let exit_cmd = ExitCmd {
            view: pending.view,
            name: pending.name,
            cmd,
            args,
        };

        if plan.background {
            bg_tasks::spawn_bg(exit_cmd);
        } else {
            dispatch(exit_cmd, plan.quit, state);
        }
        true
    }

    /// Toggle shell-splitting for the pending action, persist it, and refresh
    /// the prompt footer.
    fn toggle_split(&mut self, state: &mut MMState<'_>) {
        let Some(mut pending) = STORE::take::<PendingInput>() else {
            return;
        };
        pending.split = !pending.split;
        let split = pending.split;
        let path = paths::aliases_path();
        match AliasOverrides::load(&path) {
            Ok(mut overrides) => {
                overrides.set_split(pending.view.id.clone(), pending.name.clone(), split);
                if let Err(e) = overrides.save(&path) {
                    log::error!("Failed to save aliases to {}: {e}", collapse_tilde(&path));
                }
            }
            Err(e) => log::error!(
                "Failed to load {}: {e}; split override not saved",
                collapse_tilde(&path)
            ),
        }
        STORE::set(pending);
        self.render_footer(state);
    }

    /// Persist an alias edit, apply it to the live views, and refresh the pane.
    fn apply_alias(
        overrides_path: &Path,
        pending: PendingAlias,
        raw: &str,
        state: &mut MMState<'_>,
    ) {
        let mut overrides = match AliasOverrides::load(overrides_path) {
            Ok(overrides) => overrides,
            Err(e) => {
                log::error!(
                    "Failed to load {}: {e}; alias edit discarded",
                    collapse_tilde(overrides_path)
                );
                return;
            }
        };
        if raw.is_empty() {
            overrides.clear_alias(&pending.view_id, &pending.action_name);
        } else {
            overrides.set(pending.view_id, pending.action_name, raw.to_string());
        }

        if let Err(e) = overrides.save(overrides_path) {
            log::error!(
                "Failed to save aliases to {}: {e}",
                collapse_tilde(overrides_path)
            );
        }

        GLOBAL::with_views_mut(|views| views.apply_aliases(&overrides));
        refresh_pane(state);
    }

    fn cancel(&mut self, state: &mut MMState<'_>) {
        self.input.clear();
        STORE::take::<PendingInput>();
        STORE::take::<PendingAlias>();
        self.restore_footer(state);
    }

    fn action_help(&self, state: &mut MMState<'_>) {
        // Read the pending action out before requesting the page: the request is
        // itself stored in [`STORE`], which cannot be mutated while the pending
        // action is borrowed from it.
        let Some(pending) = STORE::get::<PendingInput>() else {
            return;
        };
        help::request_action(&pending.cmd, &pending.name, &pending.view, state);
    }

    fn action_source(&self, state: &mut MMState<'_>) {
        let Some(pending) = STORE::get::<PendingInput>() else {
            return;
        };
        source::request_source(&pending.cmd, state);
    }

    fn refresh_prompt(&mut self) {
        let inner_width = self.input.config.frame.inner_of(self.area).width;
        let prompt = STORE::with::<PendingInput, _>(|pending| {
            let cmd = if matches!(&pending.cmd.source, StoredPath::Bin(_)) {
                pending.cmd.bin_name(&pending.name, &pending.view)
            } else {
                pending.cmd.cmd_path(&pending.name, &pending.view)
            };
            let cmd = if self.area.width == 0 {
                cmd
            } else {
                truncate_cmd(&cmd, inner_width, self.max_cmd_words)
            };
            self.prompt_template
                .replace("{cmd}", &cmd)
                .replace("{name}", &pending.item.name)
        });
        let line = prompt.map(Line::raw).unwrap_or_default();
        self.input.set_prompt(Some(line));
    }

    fn separator_span(&self) -> Span<'static> {
        match self.separator {
            Some(sep) => Span::styled(format!(" {sep} "), dim_style()),
            None => Span::raw("  "),
        }
    }

    fn render_footer_parts(
        &mut self,
        state: &mut MMState<'_>,
        parts: Vec<(Option<&'static str>, Vec<Span<'static>>)>,
        interactive: bool,
    ) {
        if self.saved_footer_interactions.is_none() {
            self.saved_footer_interactions = Some(state.footer_ui.config.interactions.clone());
        }
        state.ui.toast.show(false);

        let mut spans = Vec::new();
        let mut interactions: Vec<(u8, String)> = Vec::new();
        let mut x = 0u16;
        let mut push_interaction = |at: u16, action: Option<&'static str>| {
            if !interactive {
                return;
            }
            let at = u8::try_from(at).unwrap_or(u8::MAX);
            interactions.push((at, action.unwrap_or_default().to_string()));
        };
        for (i, (action, part)) in parts.into_iter().enumerate() {
            if i > 0 {
                push_interaction(x, None);
                let sep = self.separator_span();
                x += sep.width() as u16;
                spans.push(sep);
            }
            push_interaction(x, action);
            for span in &part {
                x += span.width() as u16;
            }
            spans.extend(part);
        }
        if interactive {
            push_interaction(x, None);
        }

        state.footer_ui.config.interactions = if interactive {
            vec![interactions]
        } else {
            Vec::new()
        };
        state.footer_ui.set(Text::from(Line::from(spans)));
    }

    fn render_footer(&mut self, state: &mut MMState<'_>) {
        let Some(pending) = STORE::get::<PendingInput>() else {
            return;
        };
        let mut parts: Vec<(Option<&'static str>, Vec<Span<'static>>)> = Vec::new();

        parts.push((
            None,
            vec![
                Span::styled(submit_effect(&pending, pending.alternate), plain_style()),
                key_hint("Enter"),
            ],
        ));
        if !pending.opened_via_alternate || self.allow_double_flip {
            parts.push((
                None,
                vec![
                    Span::styled(submit_effect(&pending, !pending.alternate), plain_style()),
                    key_hint("S-Enter"),
                ],
            ));
        }
        parts.push((
            Some("split"),
            vec![
                label("split: "),
                clickable(if pending.split { "on" } else { "off" }),
                key_hint("Ctrl+S"),
            ],
        ));
        if !pending.cmd.help.is_none() {
            parts.push((Some("usage"), vec![clickable("usage"), key_hint("Alt+H")]));
        }
        if source::inspectable_source(&pending.cmd).is_some() {
            parts.push((Some("source"), vec![clickable("source"), key_hint("Alt+V")]));
        }

        self.render_footer_parts(state, parts, true);
    }

    fn render_alias_footer(&mut self, state: &mut MMState<'_>) {
        let first = if self.input.input().is_empty() {
            "Reset"
        } else {
            "Submit"
        };
        let parts = vec![
            (
                None,
                vec![Span::styled(first, plain_style()), key_hint("Enter")],
            ),
            (
                None,
                vec![
                    Span::styled("Clear", plain_style()),
                    key_hint("' ' + Enter"),
                ],
            ),
            (
                None,
                vec![Span::styled("Cancel", plain_style()), key_hint("Esc")],
            ),
        ];
        self.render_footer_parts(state, parts, false);
    }

    fn restore_footer(&mut self, state: &mut MMState<'_>) {
        if let Some(original) = self.saved_footer_interactions.take() {
            state.footer_ui.config.interactions = original;
        }
        state.ui.toast.show(true);
        state.footer_ui.init();
    }

    fn handle_edit_action(&mut self, action: &Action<RunAction>) {
        match action {
            Action::ForwardChar => self.input.forward_char(),
            Action::BackwardChar => self.input.backward_char(),
            Action::ForwardWord => self.input.forward_word(),
            Action::BackwardWord => self.input.backward_word(),
            Action::DeleteChar => self.input.delete(),
            Action::DeleteWord => self.input.delete_word(),
            Action::DeleteLineStart => self.input.delete_line_start(),
            Action::DeleteLineEnd => self.input.delete_line_end(),
            Action::ClearQuery => self.input.clear(),
            _ => {}
        }
    }
}

/// Re-enable the prompt bar without wiping the typed input, e.g. after a
/// background-task quit confirmation is answered.
fn reopen_preserved() {
    STORE::set(PreserveInputBar);
    GLOBAL::send_action(Action::Overlay(OVERLAY_INDEX));
}

fn prompt_args(pending: &PendingInput, raw: &str) -> PromptArgs {
    if raw.trim().is_empty() {
        return PromptArgs::Empty;
    }
    if pending.split {
        PromptArgs::RawShell(raw.to_string())
    } else {
        PromptArgs::Literal(raw.to_string())
    }
}

fn truncate_cmd(cmd: &str, inner_width: u16, max_words: usize) -> String {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let by_words = if max_words > 0 && words.len() > max_words {
        format!("{}…", words[..max_words].join(" "))
    } else {
        cmd.to_string()
    };

    let budget = usize::from(inner_width) / 2;
    if display_width(&by_words) <= budget {
        return by_words;
    }
    let first = words.first().copied().unwrap_or(cmd);
    let candidate = format!("{first}…");
    if display_width(&candidate) <= budget {
        return candidate;
    }
    hard_truncate(first, budget)
}

fn hard_truncate(s: &str, budget: usize) -> String {
    if budget == 0 {
        return String::new();
    }
    let ellipsis = display_width("…");
    if budget <= ellipsis {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut width = 0;
    for ch in s.chars() {
        let ch_width = display_width(&ch.to_string());
        if width + ch_width > budget - ellipsis {
            break;
        }
        out.push(ch);
        width += ch_width;
    }
    out.push('…');
    out
}

fn display_width(s: &str) -> usize {
    Span::raw(s).width()
}

fn submit_effect(pending: &PendingInput, alternate: bool) -> String {
    submit_label(&pending.cmd.run, alternate).to_string()
}

fn dim_style() -> Style {
    Style::default().fg(Color::Gray).add_modifier(Modifier::DIM)
}

fn plain_style() -> Style {
    Style::default().fg(Color::Reset)
}

fn label_style() -> Style {
    Style::default().fg(Color::Gray)
}

fn label(text: &'static str) -> Span<'static> {
    Span::styled(text, label_style())
}

fn clickable(text: &'static str) -> Span<'static> {
    Span::styled(text, Style::default().fg(Color::Cyan))
}

fn key_hint(key: &str) -> Span<'static> {
    Span::styled(format!(" ({key})"), Style::default().fg(Color::DarkGray))
}

impl Overlay<RunAction, RunItem, ()> for InputBar {
    fn on_enable(&mut self, _area: &Rect, state: &mut MMState<'_>) {
        if STORE::take::<PreserveInputBar>().is_none() {
            self.input.clear();
        }

        if let Some(pending) = STORE::get::<PendingAlias>() {
            let mut title = format!(" alias: {}/{}", pending.view_id, pending.action_name);
            if !pending.current_alias.is_empty() {
                title.push_str(&format!(" [{}]", pending.current_alias));
            }
            self.input.config.frame.title = format!("{title} ");
            self.input.set_prompt(Some(Line::raw(String::new())));
            self.render_alias_footer(state);
            return;
        }

        let has_pending = STORE::with::<PendingInput, _>(|pending| {
            self.input.config.frame.title = format!(" {} ", pending.item.name);
        })
        .is_some();
        if has_pending {
            self.refresh_prompt();
            self.render_footer(state);
        } else {
            self.input.set_prompt(Some(Line::raw(String::new())));
            self.restore_footer(state);
        }
    }

    fn on_disable(&mut self) {
        self.input.clear();
        self.input.config.frame.title.clear();
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, state: &mut MMState<'_>) -> OverlayEffect {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let pos = Position::new(mouse.column, mouse.row);
                if footer_rect(state).is_some_and(|rect| rect.contains(pos)) {
                    OverlayEffect::Passthrough
                } else {
                    OverlayEffect::None
                }
            }
            MouseEventKind::ScrollUp => self.handle_action(&Action::Up(1), state),
            MouseEventKind::ScrollDown => self.handle_action(&Action::Down(1), state),
            _ => OverlayEffect::None,
        }
    }

    fn handle_input(&mut self, c: char, state: &mut MMState<'_>) -> OverlayEffect {
        self.input.push_char(c);
        if STORE::get::<PendingAlias>().is_some() {
            self.render_alias_footer(state);
        }
        OverlayEffect::None
    }

    fn handle_paste(&mut self, content: &str, state: &mut MMState<'_>) -> OverlayEffect {
        self.input.insert_str(content);
        if STORE::get::<PendingAlias>().is_some() {
            self.render_alias_footer(state);
        }
        OverlayEffect::None
    }

    fn handle_action(
        &mut self,
        action: &Action<RunAction>,
        state: &mut MMState<'_>,
    ) -> OverlayEffect {
        match action {
            Action::Custom(RunAction::Accept) => {
                if self.submit(state, false) {
                    OverlayEffect::Disable
                } else {
                    OverlayEffect::None
                }
            }
            Action::Custom(RunAction::AlternateExecute) => {
                if self.submit(state, true) {
                    OverlayEffect::Disable
                } else {
                    OverlayEffect::None
                }
            }
            Action::Custom(RunAction::ToggleColumns) => {
                self.toggle_split(state);
                OverlayEffect::None
            }
            Action::Quit(_) => {
                self.cancel(state);
                OverlayEffect::Disable
            }
            Action::Custom(RunAction::Help) | Action::Help(_) => {
                self.action_help(state);
                OverlayEffect::None
            }
            Action::Custom(RunAction::PageSource) => {
                self.action_source(state);
                OverlayEffect::None
            }
            _ => {
                self.handle_edit_action(action);
                if STORE::get::<PendingAlias>().is_some() {
                    self.render_alias_footer(state);
                }
                OverlayEffect::None
            }
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = self.area;
        if area.height == 0 {
            return;
        }
        self.refresh_prompt();

        frame.render_widget(Clear, area);
        self.input.update_width(area.width);
        self.input.scroll_to_cursor();
        frame.render_widget(self.input.make_input(), area);
        frame.set_cursor_position(self.input.cursor_offset(&area));
    }

    fn area(&mut self, ui_area: &Rect, layout: &OverlayLayoutSettings) {
        let size = [WIDTH_HINT, SizeHint::from(self.input.height())];
        let mut area = default_area(size, layout, ui_area);
        let available_height = ui_area.height.saturating_sub(area.height);
        let offset = (available_height / 2).saturating_sub(Percentage::new(20).compute_clamped(
            available_height,
            0,
            0,
        ));
        area.y = ui_area.y + offset;
        self.area = area;
        self.refresh_prompt();
    }
}

/// Split `rect`, taking `height` rows from the top when `cut_top` is set,
/// otherwise from the bottom.
fn split_rect(rect: &mut Rect, height: u16, cut_top: bool) -> Rect {
    let height = height.min(rect.height);
    if cut_top {
        let offshoot = Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height,
        };
        rect.y += height;
        rect.height -= height;
        offshoot
    } else {
        let offshoot = Rect {
            x: rect.x,
            y: rect.y + rect.height - height,
            width: rect.width,
            height,
        };
        rect.height -= height;
        offshoot
    }
}

/// Reconstruct the footer rect so prompt-footer clicks can fall through to
/// matchmaker's click resolution while the overlay is open.
fn footer_rect(state: &MMState<'_>) -> Option<Rect> {
    let area = state.ui.area();
    let reverse = state.ui.reverse();
    let reserved = state
        .ui
        .frame()
        .height()
        .saturating_add(state.picker_ui.query.height())
        .saturating_add(matchmaker::ui::RESULTS_MIN_H);
    let toast_height = state
        .ui
        .toast
        .height(area.width)
        .min(area.height.saturating_sub(reserved));
    let mut remaining = area;
    let toast = split_rect(&mut remaining, toast_height, reverse);
    let footer_height = state.footer_ui.height().saturating_sub(toast.height);
    let full_width_footer = state.footer_ui.is_single_column()
        && state.footer_ui.config.row_connection == RowConnectionStyle::Full;
    let mut footer = if full_width_footer || !state.preview_visible() {
        split_rect(&mut remaining, footer_height, reverse)
    } else {
        Rect::default()
    };
    if state.preview_visible()
        && let Some(preview_ui) = state.preview_ui.as_ref()
    {
        let [_preview, picker] = preview_ui.split(remaining);
        let mut picker_area = state.ui.frame().inner_of(picker);
        if !full_width_footer {
            footer = split_rect(&mut picker_area, footer_height, reverse);
        }
    }
    (footer.height > 0).then_some(footer)
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, path::PathBuf};

    use super::*;
    use crate::{
        compile::{
            actions::{StoredPath, Variant},
            opts::{ActionOpt, RunOpts},
        },
        preview::HelpSource,
        view::{Cmd, RunActions, RunKind, RunView, RunViews},
    };
    use matchmaker::{
        config::RenderConfig,
        message::{Event, Interrupt},
        nucleo::{Column, ColumnIndexable, Worker},
        render::State,
        ui::{DisplayUI, PreviewUI, UI},
    };

    fn cmd() -> Cmd {
        Cmd {
            variant: Variant::Cmd("aic".to_string()),
            help: HelpSource::Command("{} --help".to_string()),
            run: RunOpts::default(),
            opts: [ActionOpt::NN].into_iter().collect(),
            tags: Vec::new(),
            source: StoredPath::Source(PathBuf::from("/dev/null")),
            remote_ref: String::new(),
            env_conditions: Default::default(),
            source_span: None,
        }
    }

    fn view() -> RunView {
        RunView {
            id: "ai".to_string(),
            actions: RunActions::new(),
            short: String::new(),
            desc: String::new(),
            paths: Vec::new(),
            envs: HashMap::new(),
            ab: String::new(),
            auto_alias: false,
        }
    }

    fn worker() -> Worker<RunItem, ()> {
        let columns = [
            Column::new("name", |item: &RunItem, _: &()| item.get_text(0)),
            Column::new("alias", |item: &RunItem, _: &()| item.get_text(1)),
            Column::new("description", |item: &RunItem, _: &()| item.get_text(2)),
        ];
        Worker::new(columns, 0)
    }

    /// `alt-h` pages the pending action's help: the request is stored for the
    /// execute interrupt handler, and the pending action survives so the bar can
    /// still submit once the pager returns.
    #[test]
    fn action_help_requests_page_without_panicking() {
        let cmd = cmd();
        STORE::set(PendingInput {
            view: view(),
            name: "aic".to_string(),
            item: RunItem {
                name: "aic".to_string(),
                alias: String::new(),
                desc: String::new(),
                visible: true,
                hidden: false,
                kind: RunKind::Cmd(cmd.clone()),
            },
            cmd,
            opened_via_alternate: false,
            alternate: false,
            split: false,
        });

        let (mut ui, mut picker) = UI::new_offline(RenderConfig::default(), worker());
        let mut footer = DisplayUI::default();
        let mut preview: Option<PreviewUI> = None;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
        let mut state = State::new();
        let mut state = state.dispatcher(&mut ui, &mut picker, &mut footer, &mut preview, &tx);

        let bar = InputBar::new(InputBarConfig::default());
        bar.action_help(&mut state);

        assert_eq!(state.interrupt(), Interrupt::Execute);
        // help::HELP_DISCRIMINANT
        assert_eq!(state.discriminant_payload, Some(1));
        assert_eq!(
            STORE::take::<help::Request>(),
            Some(help::Request::Command("aic --help".to_string()))
        );
        assert!(STORE::get::<PendingInput>().is_some());

        STORE::take::<PendingInput>();
    }

    /// `Shift+Enter` submits immediately in the opposite mode with `KeepAlive`;
    /// the default gate still rejects a double flip from an alternate-opened
    /// prompt.
    #[test]
    fn shift_enter_submits_immediately_with_keepalive() {
        let mut prompt_cmd = cmd();
        prompt_cmd.run.prompt = true;
        let normal_cmd = cmd();
        let pending = |cmd: &Cmd, opened_via_alternate: bool, alternate: bool| PendingInput {
            view: view(),
            name: "aic".to_string(),
            item: RunItem {
                name: "aic".to_string(),
                alias: String::new(),
                desc: String::new(),
                visible: true,
                hidden: false,
                kind: RunKind::Cmd(cmd.clone()),
            },
            cmd: cmd.clone(),
            opened_via_alternate,
            alternate,
            split: false,
        };

        let (mut ui, mut picker) = UI::new_offline(RenderConfig::default(), worker());
        let mut footer = DisplayUI::default();
        let mut preview: Option<PreviewUI> = None;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
        let mut state = State::new();
        let mut state = state.dispatcher(&mut ui, &mut picker, &mut footer, &mut preview, &tx);

        STORE::set(pending(&prompt_cmd, false, false));
        let mut bar = InputBar::new(InputBarConfig::default());
        bar.handle_action(&Action::Custom(RunAction::AlternateExecute), &mut state);
        assert!(STORE::get::<PendingInput>().is_none());
        let Ok(exit) = GLOBAL::get_exit().expect("expected exit command") else {
            panic!("expected exit command");
        };
        assert_eq!(exit.cmd.run.exec_mode, ExecMode::KeepAlive);

        STORE::set(pending(&normal_cmd, true, true));
        bar.handle_action(&Action::Custom(RunAction::AlternateExecute), &mut state);
        assert!(STORE::get::<PendingInput>().is_some());
        assert!(GLOBAL::get_exit().is_none());

        STORE::take::<PendingInput>();
        STORE::set(pending(&normal_cmd, true, true));
        let mut bar = InputBar::new(InputBarConfig {
            allow_double_flip: true,
            ..Default::default()
        });
        bar.handle_action(&Action::Custom(RunAction::AlternateExecute), &mut state);
        assert!(STORE::get::<PendingInput>().is_none());
        let Ok(exit) = GLOBAL::get_exit().expect("expected exit command") else {
            panic!("expected exit command");
        };
        assert_eq!(exit.cmd.run.exec_mode, ExecMode::KeepAlive);
    }

    /// Editing an alias through the bar rewrites `GLOBAL::VIEWS` in memory and
    /// persists the pin, without leaving the picker.
    #[test]
    fn alias_submit_updates_views_in_memory() {
        let dir = std::env::temp_dir().join(format!(
            "commandshell-input-bar-alias-{}",
            std::process::id()
        ));
        let path = dir.join("aliases.toml");

        let mut view = view();
        view.auto_alias = true;
        for name in ["aic", "other"] {
            view.actions.inner.insert_overwrite(RunItem {
                name: name.to_string(),
                alias: String::new(),
                desc: String::new(),
                visible: true,
                hidden: false,
                kind: RunKind::Cmd(cmd()),
            });
        }

        let mut views = RunViews::new();
        views.inner.insert_overwrite(view);
        crate::run::globals::init(views, "ai".to_string(), false);

        let (mut ui, mut picker) = UI::new_offline(RenderConfig::default(), worker());
        let mut footer = DisplayUI::default();
        let mut preview: Option<PreviewUI> = None;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
        let mut state = State::new();
        let mut state = state.dispatcher(&mut ui, &mut picker, &mut footer, &mut preview, &tx);

        let pending = |current_alias: &str| PendingAlias {
            view_id: "ai".to_string(),
            action_name: "aic".to_string(),
            current_alias: current_alias.to_string(),
        };

        InputBar::apply_alias(&path, pending(""), "zz", &mut state);

        let ai = "ai".to_string();
        let aic = "aic".to_string();
        let alias = |name: &String| {
            GLOBAL::with_views(|views| {
                views
                    .get(&ai)
                    .unwrap()
                    .actions
                    .get(name)
                    .unwrap()
                    .alias
                    .clone()
            })
        };

        assert_eq!(alias(&aic), "zz");
        assert!(!state.should_quit_nomatch);
        assert!(std::fs::read_to_string(&path).unwrap().contains("aic"));

        // an empty submit clears the pin and falls back to generated aliases
        InputBar::apply_alias(&path, pending("zz"), "", &mut state);
        let reset = alias(&aic);
        assert!(!reset.is_empty());
        assert_ne!(reset, "zz");

        // a whitespace-only submit pins an empty alias and suppresses generated aliases
        InputBar::apply_alias(&path, pending("zz"), " ", &mut state);
        assert_eq!(alias(&aic), "");

        std::fs::remove_dir_all(&dir).ok();
    }
}
