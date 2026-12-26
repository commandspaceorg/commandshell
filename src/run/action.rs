use crate::{
    alias::AliasOverrides,
    cli::paths,
    errors::RunError,
    execute::{ExitCmd, PromptArgs},
    preview::PreviewLens,
    run::{
        bg_tasks, confirm,
        globals::{
            EXEC_DISCRIMINANT, GLOBAL, InProcessExec, PendingAlias, PendingAutoAccept,
            PendingInput, PreserveInputBar, STACK, STORE,
        },
        help, input_bar,
        mm_config::{ALIAS_COL, DESCRIPTION_COL},
        mm_item::{MMState, RunPane},
        source,
    },
    view::{Cmd, RunItem, RunKind, RunView},
};
use cba::bath::collapse_tilde;
use matchmaker::{Action as MMAction, Actions, acs, message::Interrupt, ui::OverlayEffect};

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RunAction {
    Accept,
    AlternateExecute,
    HideAction,
    UnhideAction,
    UnhideAll,
    Back,
    Forward,
    All,
    Views,

    Alias,
    Help,
    ShowPreview,
    ToggleColumns,
    CyclePreviewMode,
    SetPreviewMode(PreviewLens),
    PageSource,
    ActionMenu,
    PreviewMenu,
    Detach,
    Special(String),
}

pub use RunAction as Action;

pub fn handle_special_action(s: &str, state: &mut MMState<'_>) {
    if let Some(theme_arg) = s.strip_prefix("theme: ") {
        if let Err(e) = crate::run::theme::apply_theme_in_process(theme_arg.trim(), state) {
            log::error!("Failed to apply theme in-process: {e}");
        }
    }
}

/// Remap session-ending actions through the background-task confirmation
/// overlay.
pub fn run_action_aliaser(
    action: MMAction<RunAction>,
    state: &mut MMState<'_>,
) -> Actions<RunAction> {
    if state.overlay_index().is_none() {
        match action {
            MMAction::Quit(code) => {
                if confirm::guard_bg_exit(
                    move || {
                        GLOBAL::send_action(MMAction::<RunAction>::Quit(code));
                    },
                    || {},
                ) {
                    return acs![MMAction::Overlay(confirm::OVERLAY_INDEX)];
                }
                acs![MMAction::<RunAction>::Quit(code)]
            }
            MMAction::Custom(RunAction::Accept) => {
                if STORE::get::<PreserveInputBar>().is_none()
                    && accept_is_quitting(state)
                    && confirm::guard_bg_exit(
                        || {
                            GLOBAL::send_action(MMAction::<RunAction>::Custom(RunAction::Accept));
                        },
                        || {},
                    )
                {
                    return acs![MMAction::Overlay(confirm::OVERLAY_INDEX)];
                }
                acs![MMAction::Custom(RunAction::Accept)]
            }
            other => acs![other],
        }
    } else {
        acs![action]
    }
}

fn accept_is_quitting(state: &MMState<'_>) -> bool {
    if let Some(pending) = STORE::get::<PendingAutoAccept>() {
        return item_accepts_quits(&pending.0);
    }
    state.current_raw().is_some_and(item_accepts_quits)
}

pub(crate) fn item_accepts_quits(item: &RunItem) -> bool {
    match &item.kind {
        RunKind::Cmd(cmd) => cmd_accept_quits(cmd),
        RunKind::AllCmd { cmd, .. } => cmd_accept_quits(cmd),
        RunKind::Link(link) => GLOBAL::with_views(|views| {
            let Some(view) = views.get(&link.target_view) else {
                return false;
            };
            let Some(target) = view.actions.get(&link.target_action) else {
                return false;
            };
            match &target.kind {
                RunKind::Cmd(cmd) => cmd_accept_quits(cmd),
                _ => false,
            }
        }),
        _ => false,
    }
}

fn cmd_accept_quits(cmd: &Cmd) -> bool {
    if GLOBAL::print() {
        return true;
    }
    if bg_tasks::prevents_quit() {
        return false;
    }
    !cmd.run.prompt && !cmd.run.is_background()
}

pub fn action_handler(a: RunAction, state: &mut MMState<'_>) {
    match a {
        RunAction::Accept => {
            let check = STORE::take::<PendingAutoAccept>()
                .map(|pending| pending.0)
                .or_else(|| state.current_raw().cloned());
            let Some(pick) = check else {
                return;
            };
            accept(&pick, state);
        }
        RunAction::AlternateExecute => {
            let Some(pick) = state.current_raw() else {
                return;
            };
            alternate_execute(&pick.clone(), state);
        }
        RunAction::Back => {
            if STACK::stack_prev() {
                reload(STACK::current(), state);
            };
        }
        RunAction::Forward => {
            if STACK::stack_next() {
                reload(STACK::current(), state);
            };
        }

        RunAction::All => {
            reload(RunPane::AllActions, state);
        }
        RunAction::Views => {
            reload(RunPane::AllViews, state);
        }

        RunAction::Alias => {
            let Some(pick) = state.current_raw().cloned() else {
                return;
            };
            let Some((view_id, action_name)) = action_target(&pick) else {
                return;
            };

            STORE::take::<PendingInput>();
            STORE::set(PendingAlias {
                view_id,
                action_name,
                current_alias: pick.alias.clone(),
            });
            input_bar::open_alias();
        }

        RunAction::HideAction => set_action_hidden(state, true),
        RunAction::UnhideAction => set_action_hidden(state, false),

        RunAction::UnhideAll => {
            GLOBAL::set_show_hidden(true);
            refresh_pane(state);
        }

        RunAction::Help => {
            help::request_keybinds(state);
        }

        RunAction::ShowPreview => {
            help::request_preview(state);
        }

        RunAction::CyclePreviewMode => {
            let Some(pick) = state.current_raw().cloned() else {
                return;
            };
            let available = crate::run::preview::available_lenses(&pick);
            let next = crate::run::preview::next_lens(GLOBAL::get_preview_lens(), &available);
            GLOBAL::set_preview_lens(next);
            crate::run::preview::refresh(state);
        }

        RunAction::SetPreviewMode(lens) => {
            GLOBAL::set_preview_lens(lens);
            crate::run::preview::refresh(state);
        }

        RunAction::PageSource => {
            let Some(pick) = state.current_raw().cloned() else {
                return;
            };
            if let Some((cmd, _, _)) = cmd_target(&pick) {
                source::request_source(&cmd, state);
            }
        }

        RunAction::ActionMenu => {
            GLOBAL::send_action(MMAction::Overlay(
                crate::run::menus::ACTION_MENU_OVERLAY_INDEX,
            ));
        }

        RunAction::PreviewMenu => {
            GLOBAL::send_action(MMAction::Overlay(
                crate::run::menus::PREVIEW_MENU_OVERLAY_INDEX,
            ));
        }

        RunAction::Detach => {
            let Some(pick) = state.current_raw().cloned() else {
                return;
            };
            detach_item(&pick);
        }

        RunAction::ToggleColumns => {
            let hidden = &state.picker_ui.results.config.hidden_columns;
            if hidden.contains(ALIAS_COL) {
                GLOBAL::send_action(MMAction::UnhideColumn(Some("alias".to_string())));
                GLOBAL::send_action(MMAction::UnhideColumn(Some("description".to_string())));
            } else if hidden.contains(DESCRIPTION_COL) {
                GLOBAL::send_action(MMAction::HideColumn(Some("alias".to_string())));
            } else {
                GLOBAL::send_action(MMAction::HideColumn(Some("description".to_string())));
            }
        }

        RunAction::Special(ref s) => {
            handle_special_action(s, state);
        }
    }
}

fn set_action_hidden(state: &mut MMState<'_>, hide: bool) {
    let Some(pick) = state.current_raw().cloned() else {
        return;
    };
    let Some((view_id, action_name)) = action_target(&pick) else {
        return;
    };
    let path = paths::aliases_path();
    let mut overrides = match AliasOverrides::load(&path) {
        Ok(overrides) => overrides,
        Err(e) => {
            log::error!(
                "Failed to load {}: {e}; hide change discarded",
                collapse_tilde(&path)
            );
            return;
        }
    };
    overrides.set_hidden(&view_id, &action_name, hide);
    if let Err(e) = overrides.save(&path) {
        log::error!("Failed to save aliases to {}: {e}", collapse_tilde(&path));
    }
    GLOBAL::with_views_mut(|views| views.apply_aliases(&overrides));
    refresh_pane(state);
}

pub(crate) fn action_target(pick: &RunItem) -> Option<(String, String)> {
    match STACK::current() {
        RunPane::View(view_id) if !matches!(pick.kind, RunKind::Special(_)) => {
            Some((view_id, pick.name.clone()))
        }
        RunPane::AllActions => match &pick.kind {
            RunKind::AllCmd { parent, .. } => Some((parent.clone(), pick.name.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// Resolve a picker item to the command, action name, and view it runs.
pub fn cmd_target(pick: &RunItem) -> Option<(Cmd, String, RunView)> {
    match &pick.kind {
        RunKind::Cmd(cmd) => {
            STACK::current_view().map(|view| (cmd.clone(), pick.name.clone(), view))
        }
        RunKind::AllCmd { parent, cmd } => GLOBAL::with_views(|views| {
            views
                .get(parent)
                .cloned()
                .map(|view| (cmd.clone(), pick.name.clone(), view))
        }),
        RunKind::Link(link) => GLOBAL::with_views(|views| {
            let view = views.get(&link.target_view)?.clone();
            let action = view.actions.get(&link.target_action)?;
            let RunKind::Cmd(cmd) = &action.kind else {
                return None;
            };
            Some((cmd.clone(), action.name.clone(), view))
        }),
        _ => None,
    }
}

/// Toggle the persisted shell-splitting override for the highlighted command.
pub fn toggle_split_item(pick: &RunItem) {
    let Some((_cmd, name, view)) = cmd_target(pick) else {
        return;
    };
    let path = paths::aliases_path();
    let mut overrides = match AliasOverrides::load(&path) {
        Ok(overrides) => overrides,
        Err(e) => {
            log::error!(
                "Failed to load {}: {e}; split override not saved",
                collapse_tilde(&path)
            );
            return;
        }
    };
    let next = !overrides.get_split(&view.id, &name).unwrap_or(false);
    overrides.set_split(view.id, name, next);
    if let Err(e) = overrides.save(&path) {
        log::error!("Failed to save aliases to {}: {e}", collapse_tilde(&path));
    }
    GLOBAL::with_views_mut(|views| views.apply_aliases(&overrides));
}

/// Spawn the highlighted command detached from the picker with no stdio or
/// clipboard capture.
pub fn detach_item(pick: &RunItem) {
    let Some((cmd, name, view)) = cmd_target(pick) else {
        return;
    };
    let exit_cmd = ExitCmd {
        view,
        name,
        cmd,
        args: PromptArgs::Empty,
    };
    match exit_cmd.build_detached_command() {
        Ok(mut command) => {
            if let Err(e) = command.spawn() {
                bg_tasks::error_toast(e.to_string());
            }
        }
        Err(e) => bg_tasks::error_toast(e.to_string()),
    }
}

pub fn refresh_pane(state: &mut MMState<'_>) {
    let pane = STACK::current();

    // `worker_restart` also drops the rendered-row cache, which is keyed by
    // nucleo item index and would otherwise replay the pre-edit alias text.
    state.worker_restart();
    state.picker_ui.worker.append(pane_items(&pane));
}

pub fn accept(action: &RunItem, state: &mut MMState<'_>) {
    accept_with_mode(action, false, state);
}

fn alternate_execute(action: &RunItem, state: &mut MMState<'_>) {
    accept_with_mode(action, true, state);
}

fn accept_with_mode(action: &RunItem, alternate: bool, state: &mut MMState<'_>) {
    log::debug!("accepted: {action:?} (alternate={alternate})");
    match &action.kind {
        RunKind::Special(s) => {
            handle_special_action(s, state);
        }

        RunKind::View { target, .. } => reload_view(target.clone(), state),
        RunKind::AllView { .. } => reload_view(action.name.clone(), state),

        RunKind::Cmd(cmd) => {
            let Some(view) =
                STACK::current_view().or_else(|| action.get_view().and_then(GLOBAL::get_view))
            else {
                state.should_quit_nomatch = true;
                return;
            };

            accept_cmd(view, &action.name, action, cmd, alternate, state);
        }

        RunKind::AllCmd { parent, cmd } => {
            let Some(view) = GLOBAL::get_view(parent) else {
                state.should_quit_nomatch = true;
                return;
            };

            accept_cmd(view, &action.name, action, cmd, alternate, state);
        }

        RunKind::Link(x) => {
            let Some(view) = GLOBAL::get_view(&x.target_view) else {
                state.should_quit_nomatch = true;
                return;
            };
            let Some(target) = view.actions.get(&x.target_action).cloned() else {
                GLOBAL::set_exit_err(RunError::ActionNotFound(
                    x.target_action.clone(),
                    x.target_view.clone(),
                ));
                state.should_quit_nomatch = true;
                return;
            };
            let RunKind::Cmd(cmd) = &target.kind else {
                log::error!("Link {} does not resolve to a cmd: {target:?}", target.name);
                return;
            };

            accept_cmd(view, &target.name, &target, cmd, alternate, state);
        }
    };
}

/// Read the persisted shell-splitting override for an action.
fn load_split(view_id: &str, action_name: &str) -> bool {
    AliasOverrides::load(&paths::aliases_path())
        .map(|overrides| overrides.get_split(view_id, action_name).unwrap_or(false))
        .unwrap_or_else(|e| {
            log::error!("Failed to load aliases for split override: {e}");
            false
        })
}

/// Finish accepting a command. Actions that take interactive arguments are
/// deferred until the input bar submits them; `bg` actions either open the
/// prompt or spawn directly.
fn accept_cmd(
    view: RunView,
    name: &str,
    item: &RunItem,
    cmd: &Cmd,
    alternate: bool,
    state: &mut MMState<'_>,
) {
    log::debug!("Accepted {cmd:?}");

    // `--print` never prompts: it reports the action as declared.
    if GLOBAL::print() {
        dispatch(
            ExitCmd {
                view,
                name: name.to_string(),
                cmd: cmd.clone(),
                args: PromptArgs::Empty,
            },
            true,
            state,
        );
        return;
    }

    if alternate || cmd.run.prompt {
        let split = load_split(&view.id, name);
        STORE::set(PendingInput {
            view,
            name: name.to_string(),
            item: item.clone(),
            cmd: cmd.clone(),
            opened_via_alternate: alternate,
            alternate,
            split,
        });
        input_bar::open();
        return;
    }

    if cmd.run.is_background() {
        bg_tasks::spawn_bg(ExitCmd {
            view,
            name: name.to_string(),
            cmd: cmd.clone(),
            args: PromptArgs::Empty,
        });
        return;
    }

    dispatch(
        ExitCmd {
            view,
            name: name.to_string(),
            cmd: cmd.clone(),
            args: PromptArgs::Empty,
        },
        !bg_tasks::prevents_quit(),
        state,
    );
}

/// Run a command in the picker without quitting it, or quit with it as the
/// selection.
pub fn dispatch(exit_cmd: ExitCmd, quit: bool, state: &mut MMState<'_>) {
    if !quit && !GLOBAL::print() {
        STORE::set(InProcessExec(exit_cmd));
        state.discriminant_payload = Some(EXEC_DISCRIMINANT);
        state.set_interrupt(Interrupt::Execute, String::new());
        return;
    }

    GLOBAL::set_exit_cmd_with_args(exit_cmd.view, &exit_cmd.name, &exit_cmd.cmd, exit_cmd.args);
    state.should_quit_nomatch = true;
}

fn reload_view(id: String, state: &mut MMState<'_>) {
    if GLOBAL::with_views(|views| views.get(&id).is_some()) {
        reload(RunPane::View(id), state);
    } else {
        GLOBAL::set_exit_err(RunError::ViewNotFound(id));
        state.should_quit_nomatch = true;
    }
}

/// The items shown for a pane, sorted by name.
pub fn pane_items(pane: &RunPane) -> Vec<RunItem> {
    let mut items: Vec<_> = match pane {
        RunPane::View(id) => GLOBAL::with_views(|views| {
            views
                .get(id)
                .map(|m| m.displayed_actions().cloned().collect())
                .unwrap_or_default()
        }),
        RunPane::AllActions => GLOBAL::with_views(|views| views.all_actions().collect()),
        RunPane::AllViews => GLOBAL::with_views(|views| views.all_views().collect()),
    };
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

/// Fallback [`OverlayEffect`] for actions an overlay did not handle itself:
/// passes background/internal updates through instead of swallowing them.
pub fn overlay_fallback(action: &MMAction<RunAction>) -> OverlayEffect {
    let passthrough = matches!(
        action,
        MMAction::Redraw
            | MMAction::NextPreview
            | MMAction::PrevPreview
            | MMAction::Preview(_)
            | MMAction::Help(_)
            | MMAction::SetPreview(_)
            | MMAction::SwitchPreview(_)
            | MMAction::TogglePreviewWrap
            | MMAction::PreviewUp(_)
            | MMAction::PreviewDown(_)
            | MMAction::ExpandPreview(_)
            | MMAction::ShrinkPreview(_)
            | MMAction::PreviewHalfPageUp
            | MMAction::PreviewHalfPageDown
            | MMAction::PreviewHScroll(_)
            | MMAction::PreviewScroll(_)
            | MMAction::PreviewJump
    );
    if passthrough {
        OverlayEffect::Passthrough
    } else {
        OverlayEffect::None
    }
}

fn reload(pane: RunPane, state: &mut MMState<'_>) {
    // drops the row cache so the new pane's items are not rendered from stale rows
    state.worker_restart();
    state.picker_ui.worker.append(pane_items(&pane));

    state.picker_ui.results.cursor_jump(0);
    state.picker_ui.query.clear();
    STACK::push(pane);
}

enum_from_str_display! {
    RunAction:

    units:
    Accept, AlternateExecute, HideAction, UnhideAction, UnhideAll, Alias, Back, Forward, All, Views,
    Help, ShowPreview, ToggleColumns, CyclePreviewMode, PageSource, ActionMenu, PreviewMenu,
    Detach;

    tuples:
    Special, SetPreviewMode;

    // defaults:
    // ;

    // options:
    // ;

    // lossy:
    // ;
}

// ------------- BOILERPLATE ---------------

macro_rules! enum_from_str_display {
    (
        $enum:path:
        $(units: $( $unit:ident ),* $(,)?;)?
        $(tuples: $( $tuple:ident ),* $(,)?;)?
        $(defaults: $(($default:ident, $default_value:expr)),* $(,)?;)?
        $(options: $($optional:ident),* $(,)?;)?
        $(lossy: $( $lossy:ident ),* $(,)?;)?
    ) => {
        impl std::fmt::Display for $enum {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                use $enum::*;
                match self {
                    $($( $unit => write!(f, stringify!($unit)), )*)?

                    $($( $tuple(inner) => write!(f, concat!(stringify!($tuple), "({})"), inner), )*)?

                    $($( $lossy(inner) => {
                        if inner.is_empty() {
                            write!(f, stringify!($pathbuf))
                        } else {
                            write!(f, concat!(stringify!($lossy), "({})"), std::ffi::OsString::from(inner).to_string_lossy())
                        }
                    }, )*)?

                    $($( $default(inner) => {
                        if *inner == $default_value {
                            write!(f, stringify!($default))
                        } else {
                            write!(f, concat!(stringify!($default), "({})"), inner)
                        }
                    }, )*)?

                    $($( $optional(opt) => {
                        if let Some(inner) = opt {
                            write!(f, concat!(stringify!($optional), "({})"), inner)
                        } else {
                            write!(f, stringify!($optional))
                        }
                    }, )*)?

                    /* ---------- Manually parsed ---------- */

                }
            }
        }

        impl std::str::FromStr for $enum {
            type Err = String;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let (name, data) = if let Some(pos) = s.find('(') {
                    if s.ends_with(')') {
                        (&s[..pos], Some(&s[pos + 1..s.len() - 1]))
                    } else {
                        (s, None)
                    }
                } else {
                    (s, None)
                };

                match name {
                    $($( stringify!($unit) => {
                        if data.is_some() {
                            Err(format!("Unexpected data for {}", name))
                        } else {
                            Ok(Self::$unit)
                        }
                    }, )*)?

                    $($( stringify!($tuple) => {
                        let val = data
                        .ok_or_else(|| format!("Missing data for {}", name))?
                        .parse()
                        .map_err(|_| format!("Invalid data for {}", name))?;
                        Ok(Self::$tuple(val))
                    }, )*)?

                    $($( stringify!($lossy) => {
                        let d = match data {
                            Some(val) => val.parse()
                            .map_err(|_| format!("Invalid data for {}", stringify!($lossy)))?,
                            None => Default::default(),
                        };
                        Ok(Self::$lossy(d))
                    }, )*)?

                    $($( stringify!($default) => {
                        let d = match data {
                            Some(val) => val.parse()
                            .map_err(|_| format!("Invalid data for {}", stringify!($default)))?,
                            None => $default_value,
                        };
                        Ok(Self::$default(d))
                    }, )*)?

                    $($( stringify!($optional) => {
                        let d = match data {
                            Some(val) if !val.is_empty() => {
                                Some(val.parse().map_err(|_| format!("Invalid data for {}", stringify!($optional)))?)
                            }
                            _ => None,
                        };
                        Ok(Self::$optional(d))
                    }, )*)?

                    /* ---------- Manually parsed ---------- */

                    /* ------------------------------------- */

                    _ => Err(format!("Unknown action {}", s)),
                }
            }
        }
    };
}
use enum_from_str_display;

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
        view::{RunActions, RunViews},
    };
    use matchmaker::{
        config::RenderConfig,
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

    fn view(item: &RunItem) -> RunView {
        let mut actions = RunActions::new();
        actions.inner.insert_overwrite(item.clone());

        RunView {
            id: "ai".to_string(),
            actions,
            short: String::new(),
            desc: String::new(),
            paths: Vec::new(),
            envs: HashMap::new(),
            ab: String::new(),
            auto_alias: false,
        }
    }

    fn item() -> RunItem {
        RunItem {
            name: "aic".to_string(),
            alias: String::new(),
            desc: String::new(),
            visible: true,
            hidden: false,
            kind: RunKind::Cmd(cmd()),
        }
    }

    #[test]
    fn accept_normal_action_quits_with_empty_args() {
        let item = item();

        let mut views = RunViews::new();
        views.inner.insert_overwrite(view(&item));
        crate::run::globals::init(views, "ai".to_string(), false);

        let columns = [
            Column::new("name", |item: &RunItem, _: &()| item.get_text(0)),
            Column::new("alias", |item: &RunItem, _: &()| item.get_text(1)),
            Column::new("description", |item: &RunItem, _: &()| item.get_text(2)),
        ];
        let worker = Worker::new(columns, 0);
        worker.append([item]);

        let (mut ui, mut picker) = UI::new_offline(RenderConfig::default(), worker);
        let mut footer = DisplayUI::default();
        let mut preview: Option<PreviewUI> = None;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = State::new();
        let mut state = state.dispatcher(&mut ui, &mut picker, &mut footer, &mut preview, &tx);

        action_handler(RunAction::Accept, &mut state);

        assert!(state.should_quit_nomatch);
        let Ok(exit_cmd) = GLOBAL::get_exit().expect("expected exit command") else {
            panic!("expected exit command");
        };
        assert_eq!(exit_cmd.name, "aic");
        assert_eq!(exit_cmd.args, PromptArgs::Empty);
        assert!(STORE::take::<InProcessExec>().is_none());
    }

    #[test]
    fn alternate_execute_opens_prompt_for_normal_action() {
        let item = item();

        let mut views = RunViews::new();
        views.inner.insert_overwrite(view(&item));
        crate::run::globals::init(views, "ai".to_string(), false);

        let columns = [
            Column::new("name", |item: &RunItem, _: &()| item.get_text(0)),
            Column::new("alias", |item: &RunItem, _: &()| item.get_text(1)),
            Column::new("description", |item: &RunItem, _: &()| item.get_text(2)),
        ];
        let worker = Worker::new(columns, 0);
        worker.append([item]);

        let (mut ui, mut picker) = UI::new_offline(RenderConfig::default(), worker);
        let mut footer = DisplayUI::default();
        let mut preview: Option<PreviewUI> = None;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state = State::new();
        let mut state = state.dispatcher(&mut ui, &mut picker, &mut footer, &mut preview, &tx);

        action_handler(RunAction::AlternateExecute, &mut state);

        assert!(!state.should_quit_nomatch);
        let pending = STORE::take::<PendingInput>().expect("expected pending prompt");
        assert!(pending.opened_via_alternate);
        assert!(pending.alternate);
        assert!(!pending.submit_plan().quit);
        assert!(GLOBAL::get_exit().is_none());
    }
}
