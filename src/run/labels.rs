//! Plain-language outcomes for action menu entries and prompt footer hints.

use crate::{compile::opts::RunOpts, run::bg_tasks};

/// Outcome of accepting an action (`Enter`) or submitting the prompt in standard mode.
pub(crate) fn accept_label(run: &RunOpts) -> &'static str {
    submit_label(run, false)
}

/// Outcome of alternate-executing an action (`Shift+Enter` / `Alt+Enter`).
pub(crate) fn alternate_label(run: &RunOpts) -> &'static str {
    submit_label(run, true)
}

/// Outcome of submitting an action's prompt, resolved through its alternate flag.
pub(crate) fn submit_label(run: &RunOpts, alternate: bool) -> &'static str {
    let is_bg = run.is_background();
    if is_bg {
        return if alternate {
            "Wait for exit"
        } else {
            "Background"
        };
    }

    let quit = (if alternate { run.prompt } else { !run.prompt }) && !bg_tasks::prevents_quit();
    if quit {
        "Run and exit"
    } else {
        "Run and return"
    }
}
