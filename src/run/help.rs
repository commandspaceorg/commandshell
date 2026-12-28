//! Help pages: the resolved keybindings and per-action usage.
//!
//! `alt-h` pages the resolved keybindings, or while the action input bar is
//! open the action's configured usage. Source paging lives in [`super::source`].
//! Both requests run through [`matchmaker::message::Interrupt::Execute`] so the
//! picker leaves the terminal before [`crate::pager::page`] takes it over.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Stdio,
};

use matchmaker::{
    binds::{BindMap, BindMapExt, display_help},
    config::HelpDisplayConfig,
    message::Interrupt,
    utils::text_to_ansi,
};
use matchmaker_markdown::{RenderOptions, Renderer, Theme};

use crate::{
    cli::config::{PagerConfig, cfg},
    preview::HelpSource,
    run::{
        action::RunAction,
        globals::{GLOBAL, STORE},
        mm_item::{MMState, Matchmaker},
    },
    shell::build_shell_command,
    utils::formatter::preview_cmd_run_formatter,
    view::{Cmd, RunView},
};

/// Marks a render-loop execute interrupt as a help request.
const HELP_DISCRIMINANT: u8 = 1;

/// Interactive guide embedded in the binary for the full help page.
const TUI_GUIDE: &str = include_str!("../../docs/tui.md");

/// What the next help interrupt should page.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Text(String),
    Command(String),
    File(PathBuf),
}

struct Help {
    /// Generated from the resolved binds at startup.
    keybinds: String,
    pager: PagerConfig,
    /// The compiled shell source loaded before running help commands.
    source: Option<PathBuf>,
    /// The compiled action directory, prepended to `PATH` for help commands.
    bins: PathBuf,
}

thread_local! {
    static HELP: RefCell<Option<Help>> = const { RefCell::new(None) };
}

fn with_help<R>(f: impl FnOnce(&Help) -> R) -> Option<R> {
    HELP.with(|cell| cell.borrow().as_ref().map(f))
}

/// Resolve the keybind help and remember the paths needed by action help.
pub fn init(binds: &BindMap<RunAction>) {
    let resolved = binds.resolve_semantics(&[]);
    let keybinds = text_to_ansi(&display_help(&resolved, &HelpDisplayConfig::default()));

    HELP.with(|cell| {
        *cell.borrow_mut() = Some(Help {
            keybinds,
            pager: cfg().pager.clone(),
            source: crate::shell::resolved()
                .ok()
                .and_then(|shell| shell.kind.dialect())
                .map(|dialect| cfg().generated_source(dialect)),
            bins: cfg().link_dir(),
        });
    });
}

/// Register the pager interrupt handler on the picker.
pub fn register(mm: &mut Matchmaker) {
    mm.register_interrupt_handler(Interrupt::Execute, |state| {
        if state.discriminant_payload != Some(HELP_DISCRIMINANT) {
            return;
        }
        state.discriminant_payload = None;
        state.clear_interrupt();

        let Some(request) = STORE::take::<Request>() else {
            return;
        };
        let text = match request {
            Request::Text(text) => Some(text),
            Request::Command(command) => run_command(&command),
            Request::File(path) => Some(usage_file_text(&path)),
        };

        if let Some(text) = text
            && let Some(pager) = with_help(|h| h.pager.clone())
        {
            crate::pager::page(&pager, &text);
        }
    });
}

/// Page the resolved keybindings.
pub fn request_keybinds(state: &mut MMState<'_>) {
    if let Some(keybinds) = with_help(|h| h.keybinds.clone()) {
        request_page(state, Request::Text(keybinds));
    }
}

/// Page the interactive guide followed by the resolved keybindings.
pub fn request_preview(state: &mut MMState<'_>) {
    if let Some(keybinds) = with_help(|h| h.keybinds.clone()) {
        request_page(state, Request::Text(render_guide(&keybinds)));
    }
}

fn render_guide(keybinds: &str) -> String {
    let markdown = format!("{}\n\n## Binds\n", TUI_GUIDE.trim_end());
    let width = ratatui::crossterm::terminal::size()
        .ok()
        .map(|(width, _)| width as usize);
    let doc = Renderer::new(Theme::default()).render(
        &markdown,
        &RenderOptions {
            width,
            wrap_prose: false,
            ..Default::default()
        },
    );
    let mut out = doc.ansi.trim_end().to_string();
    if !keybinds.trim().is_empty() {
        out.push_str("\n\n");
        out.push_str(keybinds.trim_end());
    }
    out
}

/// Page the usage of the action the input bar is collecting arguments for.
pub fn request_action(cmd: &Cmd, name: &str, view: &RunView, state: &mut MMState<'_>) {
    if cmd.help.is_none() {
        return;
    }
    let request = match &cmd.help {
        HelpSource::Command(template) => Request::Command(preview_cmd_run_formatter(
            template,
            &cmd.cmd_path(name, view),
        )),
        HelpSource::File(path) => Request::File(path.clone()),
        HelpSource::None => return,
    };
    request_page(state, request);
}

pub(crate) fn request_page(state: &mut MMState<'_>, request: Request) {
    STORE::set(request);
    state.discriminant_payload = Some(HELP_DISCRIMINANT);
    state.set_interrupt(Interrupt::Execute, String::new());
}

/// Read a file-backed usage source directly for previewing or paging.
pub fn usage_file_text(path: &Path) -> String {
    let display = GLOBAL::get_misc().display_path(path);
    std::fs::read_to_string(path).unwrap_or_else(|_| format!("Help file not found: {display}"))
}

/// Run a help command in a minimal, non-login shell that loads the compiled
/// source, so shell functions defined there can be resolved.
fn run_command(command: &str) -> Option<String> {
    let shell = crate::shell::resolved().ok()?;
    let mut cmd = with_help(|help| {
        build_shell_command(&shell, help.source.as_deref(), &help.bins, command, false)
    })?;
    let output = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()?;

    let stdout = String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string();
    if !stdout.is_empty() {
        return Some(stdout);
    }

    let stderr = String::from_utf8_lossy(&output.stderr)
        .trim_end()
        .to_string();
    (!stderr.is_empty()).then_some(stderr)
}
