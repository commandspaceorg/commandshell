//! Source inspection for the source preview lens and pager.

use std::io::Read;
use std::path::Path;

use matchmaker::utils::text_to_ansi;

use crate::{
    cli::config::VIEW_FILENAME,
    compile::actions::{StoredPath, Variant},
    run::{
        globals::GLOBAL,
        help::{self, Request},
        mm_item::MMState,
    },
    view::{Cmd, RunView},
};

/// Largest executable file inspected by the source lens/pager.
const MAX_INSPECT_BYTES: u64 = 64 * 1024;

/// Page the inspectable source of the highlighted/current action.
pub fn request_source(cmd: &Cmd, state: &mut MMState<'_>) {
    if let Some((header, text)) = inspectable_source(cmd) {
        let styles = GLOBAL::get_active_preview_styles();
        let mut lines = vec![matchmaker::nucleo::text::Line::from(
            matchmaker::nucleo::text::Span::styled(header, styles.source_path),
        )];
        if !text.is_empty() {
            lines.extend(
                text.lines()
                    .map(|line| matchmaker::nucleo::text::Line::raw(line.to_string())),
            );
        }
        let doc = matchmaker::nucleo::text::Text::from(lines);
        help::request_page(state, Request::Text(text_to_ansi(&doc)));
    }
}

/// Inspect an action's source text for the source lens and pager.
///
/// Returns the abbreviated path header and the inspectable text. Inline
/// commands show their command body directly, shell files show the full
/// source, and executables are inspectable only when their first 64 KiB decode
/// as UTF-8 without NUL bytes.
pub fn inspectable_source(cmd: &Cmd) -> Option<(String, String)> {
    let display = |path: &Path| GLOBAL::get_misc().display_path(path);

    match &cmd.variant {
        Variant::Cmd(body) => Some((display(cmd.source.as_path()), body.clone())),
        Variant::Skip => None,
        Variant::None | Variant::Alias(_) => match &cmd.source {
            StoredPath::Source(path) => {
                let text = std::fs::read_to_string(path).ok()?;
                Some((display(path), text))
            }
            StoredPath::Bin(path) => {
                let file = std::fs::File::open(path).ok()?;
                let mut buf = Vec::new();
                file.take(MAX_INSPECT_BYTES).read_to_end(&mut buf).ok()?;
                if buf.contains(&0) {
                    return None;
                }
                let text = match std::str::from_utf8(&buf) {
                    Ok(_) => String::from_utf8(buf).ok()?,
                    // A multi-byte character cut at the 64 KiB boundary leaves an
                    // incomplete trailing sequence; keep the valid prefix.
                    Err(e) if e.error_len().is_none() => {
                        let valid = e.valid_up_to();
                        buf.truncate(valid);
                        String::from_utf8(buf).ok()?
                    }
                    Err(_) => return None,
                };
                Some((display(path), text))
            }
        },
    }
}

/// Inspect a view's local `commandshell.toml` for the source lens.
pub fn inspectable_view_source(view: &RunView) -> Option<(String, String)> {
    let config_path = view.paths.iter().find_map(|path| {
        let candidate = if path.is_file() {
            path.clone()
        } else {
            path.join(VIEW_FILENAME)
        };
        candidate.is_file().then_some(candidate)
    })?;
    let text = std::fs::read_to_string(&config_path).ok()?;
    Some((GLOBAL::get_misc().display_path(&config_path), text))
}
