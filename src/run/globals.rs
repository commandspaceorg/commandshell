use crate::{
    execute::ExitCmd,
    run::{bg_tasks, mm_item::RunPane},
    view::{Cmd, RunItem, RunView, RunViews},
};
use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::HashMap,
};

/// Marks an execute interrupt as an in-process action run.
pub const EXEC_DISCRIMINANT: u8 = 2;

/// An accepted action waiting for the input bar to collect its arguments.
#[derive(Debug, Clone)]
pub struct PendingInput {
    pub view: RunView,
    pub name: String,
    pub item: RunItem,
    pub cmd: Cmd,
    /// Whether the prompt was opened via `AlternateExecute`.
    pub opened_via_alternate: bool,
    /// Whether the current submit targets the alternate lifecycle.
    pub alternate: bool,
    /// Whether prompt arguments are evaluated by the shell.
    pub split: bool,
}

/// One-shot flag telling the input bar to preserve its contents when re-enabled
/// after a background-task quit confirmation.
#[derive(Debug, Clone, Copy)]
pub struct PreserveInputBar;

/// Item accepted via exact-alias auto-accept, preserved across the background
/// task exit confirmation so the re-dispatched accept targets the same item.
#[derive(Debug, Clone)]
pub struct PendingAutoAccept(pub RunItem);

/// The plan for submitting the input bar for a pending action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmitPlan {
    /// Spawn the command as an asynchronous background copy task.
    pub background: bool,
    /// Quit the picker with the command.
    pub quit: bool,
    /// Run the action in the foreground with `ExecMode::KeepAlive`.
    pub force_keepalive: bool,
}

impl PendingInput {
    /// Resolve the submit lifecycle for the currently selected prompt mode.
    pub fn submit_plan(&self) -> SubmitPlan {
        let is_bg = self.cmd.run.is_background();
        let is_prompt = self.cmd.run.prompt;
        let force_keepalive = self.opened_via_alternate || self.alternate;
        let background = is_bg && !force_keepalive;
        let quit = if self.alternate {
            is_prompt || is_bg
        } else {
            !is_prompt && !is_bg
        };
        SubmitPlan {
            background,
            quit: quit && !bg_tasks::prevents_quit(),
            force_keepalive,
        }
    }
}

/// A command to run without quitting the picker, handed to the execute
/// interrupt handler.
pub struct InProcessExec(pub ExitCmd);

/// An action whose display alias is being edited in the input bar.
#[derive(Debug, Clone)]
pub struct PendingAlias {
    pub view_id: String,
    pub action_name: String,
    pub current_alias: String,
}

thread_local! {
    static TLS_MAP: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::new(HashMap::new());
}

/// Type-keyed thread-local store for runtime state and one-shot handoffs.
pub struct STORE;

impl STORE {
    pub fn set<T: 'static>(value: T) {
        TLS_MAP.with(|map| {
            map.borrow_mut().insert(TypeId::of::<T>(), Box::new(value));
        });
    }

    pub fn get<T: Clone + 'static>() -> Option<T> {
        TLS_MAP.with(|map| {
            map.borrow()
                .get(&TypeId::of::<T>())
                .and_then(|v| v.downcast_ref::<T>())
                .cloned()
        })
    }

    pub fn take<T: 'static>() -> Option<T> {
        TLS_MAP.with(|map| {
            map.borrow_mut()
                .remove(&TypeId::of::<T>())
                .and_then(|v| v.downcast::<T>().ok())
                .map(|b| *b)
        })
    }

    pub fn with<T: 'static, R>(f: impl FnOnce(&T) -> R) -> Option<R> {
        TLS_MAP.with(|map| {
            let borrow = map.borrow();
            borrow
                .get(&TypeId::of::<T>())
                .and_then(|v| v.downcast_ref::<T>())
                .map(f)
        })
    }
}

#[allow(non_snake_case)]
pub mod GLOBAL {
    use std::cell::{Cell, RefCell};

    use matchmaker::{
        action::Action, config::RenderConfig, event::RenderSender, message::RenderCommand,
        preview::previewer::PreviewMessage,
    };

    use crate::{
        errors::RunError,
        execute::{ExitCmd, PromptArgs},
        preview::PreviewLens,
        run::{
            action::RunAction,
            globals::STORE,
            mm_config::{MiscConfig, PreviewDisplayConfig},
        },
        view::{Cmd, RunView, RunViews},
    };

    static BASE_PREVIEW_STYLES: std::sync::OnceLock<PreviewDisplayConfig> =
        std::sync::OnceLock::new();
    static MISC: std::sync::OnceLock<MiscConfig> = std::sync::OnceLock::new();

    thread_local! {
        pub(super) static VIEWS: RefCell<Option<RunViews>> = const { RefCell::new(None) };
        static PRINT: Cell<bool> = const { Cell::new(false) };
        static RENDER_TX: RefCell<Option<RenderSender<RunAction>>> = const { RefCell::new(None) };
        static PREVIEW_TX: RefCell<Option<tokio::sync::watch::Sender<PreviewMessage>>> =
            const { RefCell::new(None) };
        static BASE_RENDER: RefCell<Option<RenderConfig>> = const { RefCell::new(None) };
        static PREVIEW_LENS: Cell<PreviewLens> = const { Cell::new(PreviewLens::Summary) };
        static SHOW_HIDDEN: Cell<bool> = const { Cell::new(false) };
    }

    pub fn set_exit_cmd_with_args(view: RunView, name: &str, cmd: &Cmd, args: PromptArgs) {
        STORE::set::<Result<ExitCmd, RunError>>(Ok(ExitCmd {
            view,
            name: name.to_string(),
            cmd: cmd.clone(),
            args,
        }));
    }

    pub fn set_exit_err(e: RunError) {
        STORE::set::<Result<ExitCmd, RunError>>(Err(e));
    }

    pub fn get_exit() -> Option<Result<ExitCmd, RunError>> {
        STORE::take::<Result<ExitCmd, RunError>>()
    }

    pub fn set_print(print: bool) {
        PRINT.set(print);
    }

    /// Whether the picker dumps the selected action instead of running it.
    pub fn print() -> bool {
        PRINT.get()
    }

    pub fn set_render_tx(tx: RenderSender<RunAction>) {
        RENDER_TX.with(|cell| *cell.borrow_mut() = Some(tx));
    }

    /// Queue an action on the render loop, e.g. to open an overlay.
    pub fn send_action(action: impl Into<Action<RunAction>>) {
        RENDER_TX.with(|cell| {
            if let Some(tx) = cell.borrow().as_ref() {
                let _ = tx.send(RenderCommand::Action(action.into()));
            }
        });
    }

    /// Clone the render sender for background tasks that need to wake the UI.
    pub fn render_tx() -> Option<RenderSender<RunAction>> {
        RENDER_TX.with(|cell| cell.borrow().clone())
    }

    /// Queue a raw render command on the render loop, e.g. a redraw after a toast.
    pub fn send_mm(msg: RenderCommand<RunAction>) {
        if let Some(tx) = render_tx() {
            let _ = tx.send(msg);
        }
    }

    pub fn set_preview_lens(lens: PreviewLens) {
        PREVIEW_LENS.with(|cell| cell.set(lens));
    }

    pub fn get_preview_lens() -> PreviewLens {
        PREVIEW_LENS.with(|cell| cell.get())
    }

    /// Whether user-hidden actions are temporarily revealed for this session.
    pub fn show_hidden() -> bool {
        SHOW_HIDDEN.with(|cell| cell.get())
    }

    pub fn set_show_hidden(show: bool) {
        SHOW_HIDDEN.with(|cell| cell.set(show));
    }

    pub fn set_preview_tx(tx: tokio::sync::watch::Sender<PreviewMessage>) {
        PREVIEW_TX.with(|cell| *cell.borrow_mut() = Some(tx));
    }

    pub fn send_preview(msg: PreviewMessage) {
        PREVIEW_TX.with(|cell| {
            if let Some(tx) = cell.borrow().as_ref() {
                let _ = tx.send(msg);
            }
        });
    }

    pub fn set_base_render(render: RenderConfig) {
        BASE_RENDER.with(|cell| *cell.borrow_mut() = Some(render));
    }

    pub fn get_base_render() -> Option<RenderConfig> {
        BASE_RENDER.with(|cell| cell.borrow().clone())
    }

    pub fn init_base_preview_styles(styles: PreviewDisplayConfig) {
        let _ = BASE_PREVIEW_STYLES.set(styles);
    }

    pub fn get_base_preview_styles() -> &'static PreviewDisplayConfig {
        BASE_PREVIEW_STYLES.get_or_init(PreviewDisplayConfig::default)
    }

    pub fn set_active_preview_styles(styles: PreviewDisplayConfig) {
        STORE::set(styles);
    }

    pub fn get_active_preview_styles() -> PreviewDisplayConfig {
        STORE::get::<PreviewDisplayConfig>().unwrap_or_else(|| get_base_preview_styles().clone())
    }

    pub fn init_misc(misc: MiscConfig) {
        let _ = MISC.set(misc);
    }

    pub fn get_misc() -> &'static MiscConfig {
        MISC.get_or_init(MiscConfig::default)
    }

    pub fn with_views<F, R>(f: F) -> R
    where
        F: FnOnce(&RunViews) -> R,
    {
        VIEWS.with(|cell| {
            let borrow = cell.borrow();
            let views = borrow.as_ref().expect("Views should be initialized!");
            f(views)
        })
    }

    pub fn with_views_mut<F, R>(f: F) -> R
    where
        F: FnOnce(&mut RunViews) -> R,
    {
        VIEWS.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let views = borrow.as_mut().expect("Views should be initialized!");
            f(views)
        })
    }

    pub fn get_view(target: &String) -> Option<RunView> {
        let view = with_views(|m| m.get(target).cloned());
        if view.is_none() {
            set_exit_err(RunError::ViewNotFound(target.to_string()));
        }
        view
    }
}

/// All global methods can be called iff this has been called.
///
/// `print` selects the launcher's exit behavior: actions are dumped instead of
/// executed, and `prompt` actions do not open the input bar.
pub fn init(views: RunViews, current_id: String, print: bool) {
    GLOBAL::VIEWS.with(|cell| *cell.borrow_mut() = Some(views));
    GLOBAL::set_print(print);
    GLOBAL::set_preview_lens(crate::preview::PreviewLens::Summary);
    GLOBAL::set_show_hidden(false);
    let pane = match current_id.as_str() {
        "actions" => RunPane::AllActions,
        "views" => RunPane::AllViews,
        _ => RunPane::View(current_id),
    };
    STACK::init(pane);
}

thread_local! {
    static STACK: RefCell<STACK> = const { RefCell::new(STACK::new()) }
}

pub struct STACK {
    stack: Vec<RunPane>,
    index: usize,
}

impl STACK {
    // ------------------------------- GENERIC -------------------------------

    const fn new() -> Self {
        Self {
            stack: Vec::new(),
            index: 0,
        }
    }

    pub fn init(m: RunPane) {
        STACK.with(|s| {
            *s.borrow_mut() = Self {
                stack: vec![m],
                index: 0,
            }
        });
    }

    pub fn push(m: RunPane) {
        STACK.with(|cell| {
            let Self { stack, index } = &mut *cell.borrow_mut();

            stack.truncate(*index + 1);
            *index += 1;

            log::debug!("Pushed: {m:?}");
            stack.push(m);
        });
    }

    pub fn stack_prev() -> bool {
        STACK.with(|cell| {
            let Self { index, .. } = &mut *cell.borrow_mut();
            if *index > 0 {
                *index -= 1;
                true
            } else {
                false
            }
        })
    }

    pub fn stack_next() -> bool {
        STACK.with(|cell| {
            let Self { stack, index, .. } = &mut *cell.borrow_mut();
            if *index < stack.len() - 1 {
                *index += 1;
                true
            } else {
                false
            }
        })
    }

    pub fn current() -> RunPane {
        STACK.with(|cell| {
            let Self { stack, index, .. } = &*cell.borrow();
            stack[*index].clone()
        })
    }

    pub fn with_current<R, F: FnOnce(&RunPane) -> R>(f: F) -> R {
        STACK.with(|cell| {
            let Self { stack, index, .. } = &*cell.borrow();
            f(&stack[*index])
        })
    }

    // --------------------------------------------------------------

    pub fn current_view() -> Option<RunView> {
        Self::with_current(|c| match c {
            RunPane::View(id) => GLOBAL::with_views(|views| views.get(id).cloned()),
            _ => None,
        })
    }
}
