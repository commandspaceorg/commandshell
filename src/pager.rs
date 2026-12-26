//! Fullscreen paging for help pages.
//!
//! The picker leaves the alternate screen before [`matchmaker::message::Interrupt::Execute`]
//! handlers run, so a pager started from one owns a normal terminal and the
//! picker redraws when it returns. The target mirrors the picker: stderr when
//! it is a terminal, otherwise the controlling tty, leaving stdout free for
//! the picker's selection output.

use std::io::IsTerminal;

use cba::broc::TTY_HANDLE;
use minus::{LineNumbers, Pager, hooks::Hook};

use crate::cli::config::PagerConfig;

/// Page `text` in a fullscreen pager. Without a terminal sink the text is
/// dropped rather than written to the picker's output stream.
pub fn page(cfg: &PagerConfig, text: &str) {
    if text.trim().is_empty() {
        return;
    }

    let pager = Pager::new();

    // minus exits the process on quit by default; the picker must resume.
    let _ = pager.remove_hook(Hook::PostPagerExit, 1);
    let _ = pager.add_hook(Hook::PostPagerExit, 1, Box::new(|_| {}));

    let sink_set = if std::io::stderr().is_terminal() {
        pager.set_output_sink(std::io::stderr()).is_ok()
    } else if let Some(tty) = TTY_HANDLE.as_ref().and_then(|tty| tty.try_clone().ok()) {
        pager.set_output_sink(tty).is_ok()
    } else {
        false
    };
    if !sink_set {
        log::debug!("No terminal available for paging");
        return;
    }

    // Help is explicitly requested, so page even when the text fits.
    let _ = pager.set_run_no_overflow(true);
    let _ = pager.set_line_numbers(if cfg.line_numbers {
        LineNumbers::Enabled
    } else {
        LineNumbers::Disabled
    });
    if cfg.horizontal_scroll {
        let _ = pager.horizontal_scroll(true);
    }
    let _ = pager.set_smart_case(cfg.smart_case);

    let prompt = cfg.prompt.as_deref().unwrap_or("alt-h for help, q to quit");
    let _ = pager.set_prompt(prompt.replace('\n', " "));

    let mut input_register = minus::input::HashedEventRegister::default();
    input_register.add_help_key(&[]);
    if cfg.mouse_horizontal_scroll {
        input_register.add_horizontal_mouse_scroll();
    }
    let _ = pager.set_input_classifier(Box::new(input_register));

    if let Err(e) = pager.set_text(text.to_string()) {
        log::error!("Failed to load pager text: {e}");
        return;
    }

    if let Err(e) = minus::page_all(pager) {
        log::error!("Failed to page help: {e}");
    }
}
