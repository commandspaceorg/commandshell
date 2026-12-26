//! Asynchronous background execution for `bg` / `copy` actions.
//!
//! Tasks run on the Tokio runtime while the picker stays interactive. Their
//! `stdout` is copied to the clipboard via OSC 52 on success, and progress plus
//! ephemeral completion/error toasts are maintained in the shared toast log.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use matchmaker::{message::RenderCommand, ui::toast};
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

use crate::{execute::ExitCmd, run::globals::GLOBAL, utils::osc52};

/// Discriminant for the persistent `Running: <names>` progress toast. Cursor
/// movement and prompt clears only drop other toasts.
const RUNNING_DISCRIMINANT: u8 = 0x80;

/// Discriminant for ephemeral runtime toasts (completions, errors).
const EPHEMERAL_DISCRIMINANT: u8 = 0x40;

const RUNNING_PREFIX: &str = "Running";
const MAX_PREVIEW_CHARS: usize = 32;

static ACTIVE: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Number of background tasks currently in flight.
pub fn active_count() -> usize {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// Whether active background tasks keep command execution in the picker.
pub fn prevents_quit() -> bool {
    crate::cli::config::cfg().run.no_quit_with_background_tasks && active_count() > 0
}

/// RAII guard for one in-flight background task. Registering/unregistering the
/// task and updating the `Running: <names>` toast happen together under the
/// active-list lock, so the toast always matches the tracked tasks.
struct ActiveTask {
    id: u64,
}

impl ActiveTask {
    fn new(name: String) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            active.push((id, name));
            update_running(&active);
        }
        wake_ui();
        Self { id }
    }
}

impl Drop for ActiveTask {
    fn drop(&mut self) {
        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            active.retain(|(id, _)| *id != self.id);
            update_running(&active);
        }
        wake_ui();
    }
}

/// Clear ephemeral completion/error toasts while preserving the persistent
/// `Running` toast and any input-bar hint.
pub fn clear_ephemeral() {
    let changed = toast::retain(|entry| entry.discriminant != EPHEMERAL_DISCRIMINANT);
    if changed {
        wake_ui();
    }
}

/// Push an ephemeral error toast (`err: ...`).
pub fn error_toast(msg: impl Into<String>) {
    let prefix = Span::styled("err", Style::default().fg(Color::Red));
    push_ephemeral(prefix, vec![Line::from(msg.into())]);
}

/// Spawn `exit_cmd` asynchronously, tracking it in the persistent running
/// toast and copying its stdout to the clipboard on success.
pub fn spawn_bg(exit_cmd: ExitCmd) {
    let cmd = match exit_cmd.build_bg_command() {
        Ok(cmd) => cmd,
        Err(e) => {
            error_toast(e.to_string());
            return;
        }
    };

    let guard = ActiveTask::new(exit_cmd.name.clone());
    tokio::spawn(async move {
        let result = tokio::process::Command::from(cmd).output().await;

        match result {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let trimmed = stdout.trim_end_matches(['\r', '\n']);
                let copy = osc52::write_osc52(trimmed);
                drop(guard);

                match copy {
                    Ok(()) => completion_toast(trimmed),
                    Err(e) => error_toast(e.to_string()),
                }
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                drop(guard);
                output_error_toast(&stderr, &stdout);
            }
            Err(e) => {
                drop(guard);
                error_toast(e.to_string());
            }
        }
    });
}

fn update_running(active: &[(u64, String)]) {
    if active.is_empty() {
        toast::Scoped(RUNNING_DISCRIMINANT).remove(RUNNING_PREFIX);
    } else {
        let names = active
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = Span::styled(RUNNING_PREFIX, Style::default().fg(Color::Cyan));
        toast::Scoped(RUNNING_DISCRIMINANT).replace(prefix, Line::from(names), false);
    }
}

fn push_ephemeral(prefix: Span<'static>, message: Vec<Line<'static>>) {
    toast::with_log(|entries| {
        entries.push(toast::ToastEntry {
            prefix,
            message,
            discriminant: EPHEMERAL_DISCRIMINANT,
        });
    });
    wake_ui();
}

fn completion_toast(stdout: &str) {
    let preview = (!stdout.is_empty())
        .then(|| stdout.lines().find(|line| !line.trim().is_empty()))
        .flatten();

    match preview {
        Some(first) => {
            let prefix = Span::styled("Copied", Style::default().fg(Color::Green));
            push_ephemeral(prefix, vec![Line::from(truncate_preview(first))]);
        }
        None => {
            let line = Line::from(Span::styled(
                "Copied (empty)",
                Style::default().fg(Color::Green),
            ));
            push_ephemeral(Span::raw(""), vec![line]);
        }
    }
}

fn truncate_preview(first: &str) -> String {
    let mut out: String = first.chars().take(MAX_PREVIEW_CHARS).collect();
    if first.chars().count() > MAX_PREVIEW_CHARS {
        out.push('…');
    }
    out
}

fn output_error_toast(stderr: &str, stdout: &str) {
    let mut parts: Vec<String> = Vec::new();
    for stream in [stderr, stdout] {
        for line in stream.trim_end_matches(['\r', '\n']).lines() {
            if !line.trim().is_empty() {
                parts.push(line.to_string());
            }
        }
    }
    if parts.is_empty() {
        parts.push("command failed".to_string());
    }

    let prefix = Span::styled("err", Style::default().fg(Color::Red));
    let message = parts.into_iter().map(Line::from).collect();
    push_ephemeral(prefix, message);
}

fn wake_ui() {
    GLOBAL::send_mm(RenderCommand::Redraw);
}
