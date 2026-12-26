use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use matchmaker::config::PartialRenderConfig;
use matchmaker_partial::Apply;

use cba::bath::collapse_tilde;

use super::mm_item::MMState;
use crate::cli::paths;
use crate::view::{RunActions, RunItem, RunKind, RunView};

pub const THEME_VIEW_ID: &str = "themes";
pub const NONE_THEME_NAME: &str = "none";

/// Extract the description from the initial commented section of a theme file.
fn extract_theme_description(path: &Path) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    extract_theme_description_from_str(&content)
}

/// All bundled themes shipped with the binary as `(name, toml_content)` pairs.
pub fn bundled_theme_entries() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "alfred-classic",
            include_str!("../../assets/themes/alfred-classic.toml"),
        ),
        (
            "ansi-amber",
            include_str!("../../assets/themes/ansi-amber.toml"),
        ),
        (
            "ansi-classic",
            include_str!("../../assets/themes/ansi-classic.toml"),
        ),
        (
            "ansi-matrix",
            include_str!("../../assets/themes/ansi-matrix.toml"),
        ),
        (
            "ansi-monochrome",
            include_str!("../../assets/themes/ansi-monochrome.toml"),
        ),
        (
            "ansi-retro-blue",
            include_str!("../../assets/themes/ansi-retro-blue.toml"),
        ),
        (
            "catppuccin-mocha",
            include_str!("../../assets/themes/catppuccin-mocha.toml"),
        ),
        (
            "charcoal-terracotta",
            include_str!("../../assets/themes/charcoal-terracotta.toml"),
        ),
        ("dracula", include_str!("../../assets/themes/dracula.toml")),
        (
            "editorial-paper",
            include_str!("../../assets/themes/editorial-paper.toml"),
        ),
        (
            "everforest",
            include_str!("../../assets/themes/everforest.toml"),
        ),
        (
            "gruvbox-dark",
            include_str!("../../assets/themes/gruvbox-dark.toml"),
        ),
        (
            "midnight-slate",
            include_str!("../../assets/themes/midnight-slate.toml"),
        ),
        (
            "monochrome",
            include_str!("../../assets/themes/monochrome.toml"),
        ),
        ("nord", include_str!("../../assets/themes/nord.toml")),
        (
            "raycast-dark",
            include_str!("../../assets/themes/raycast-dark.toml"),
        ),
        (
            "raycast-light",
            include_str!("../../assets/themes/raycast-light.toml"),
        ),
        (
            "raycast-magenta",
            include_str!("../../assets/themes/raycast-magenta.toml"),
        ),
        (
            "rose-pine",
            include_str!("../../assets/themes/rose-pine.toml"),
        ),
        (
            "spotlight-macos",
            include_str!("../../assets/themes/spotlight-macos.toml"),
        ),
        (
            "tokyo-night",
            include_str!("../../assets/themes/tokyo-night.toml"),
        ),
        (
            "tokyo-night-ansi",
            include_str!("../../assets/themes/tokyo-night-ansi.toml"),
        ),
    ]
}

fn extract_theme_description_from_str(content: &str) -> String {
    let mut comments = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#') {
            let desc = comment.trim();
            if !desc.is_empty() {
                comments.push(desc.to_string());
            }
        } else {
            break;
        }
    }
    comments.join(" ")
}

/// Construct a `RunView` representing all available themes in `themes_dir` and bundled themes.
pub fn theme_view(themes_dir: &Path) -> anyhow::Result<RunView> {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Prefer user themes dir (e.g. ~/.config/commandshell/themes) when present.
    if themes_dir.exists() {
        for entry in std::fs::read_dir(themes_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("toml") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if stem == NONE_THEME_NAME {
                        continue;
                    }
                    let desc = extract_theme_description(&path);
                    seen.insert(stem.to_string());
                    entries.push((stem.to_string(), desc));
                }
            }
        }
    }

    // Also include bundled themes shipped with the binary so `run themes` works
    // even without a populated themes directory on disk.
    for &(name, content) in bundled_theme_entries() {
        if seen.contains(name) {
            continue;
        }
        let desc = extract_theme_description_from_str(content);
        entries.push((name.to_string(), desc));
    }

    entries.push((
        NONE_THEME_NAME.to_string(),
        "Default theme (removes theme symlink)".to_string(),
    ));
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut actions = RunActions::new();
    for (name, desc) in entries {
        actions.inner.insert_overwrite(RunItem {
            name: name.clone(),
            alias: String::new(),
            desc,
            visible: true,
            hidden: false,
            kind: RunKind::Special(format!("theme: {name}")),
        });
    }

    Ok(RunView {
        id: THEME_VIEW_ID.to_string(),
        actions,
        short: String::new(),
        desc: "Theme selector".to_string(),
        paths: vec![themes_dir.to_path_buf()],
        envs: HashMap::new(),
        ab: "Interactive theme switcher and previewer".to_string(),
        auto_alias: false,
    })
}

/// Parse theme file content into PartialRenderConfig and optional PartialPreviewDisplayConfig.
pub fn parse_theme_content(
    content: &str,
) -> Result<
    (
        PartialRenderConfig,
        Option<crate::run::mm_config::PartialPreviewDisplayConfig>,
    ),
    toml::de::Error,
> {
    let mut table: toml::Table = toml::from_str(content)?;
    let preview_styles: Option<crate::run::mm_config::PartialPreviewDisplayConfig> = table
        .remove("preview_styles")
        .map(|v| v.try_into())
        .transpose()?;
    let render_partial: PartialRenderConfig = table.try_into()?;
    Ok((render_partial, preview_styles))
}

/// Apply a theme to the active interactive state in-process, and update or remove the persistent theme symlink.
pub fn apply_theme_in_process(theme_spec: &str, state: &mut MMState<'_>) -> anyhow::Result<()> {
    // Clone clean base RenderConfig so previous theme partials don't leak/contaminate
    let mut render = crate::run::globals::GLOBAL::get_base_render().unwrap_or_default();
    let mut preview_styles = crate::run::globals::GLOBAL::get_base_preview_styles().clone();

    let target_path = if theme_spec == NONE_THEME_NAME {
        None
    } else {
        let path = resolve_theme_path(theme_spec);
        if !path.is_file() {
            anyhow::bail!("Theme file not found: {}", collapse_tilde(&path));
        }

        let content = std::fs::read_to_string(&path)?;
        let (partial, theme_preview) = parse_theme_content(&content)?;
        render.apply(partial);
        if let Some(theme_preview) = theme_preview {
            preview_styles.apply(theme_preview);
        }
        Some(path)
    };

    crate::run::globals::GLOBAL::set_active_preview_styles(preview_styles);

    render.results.hidden_columns = state.picker_ui.results.config.hidden_columns.clone();
    state.ui.config = render.ui;
    state.picker_ui.query.config = render.query;
    state.picker_ui.results.config = render.results;
    state.picker_ui.status.status_config = render.status;
    state.footer_ui.config = render.footer;
    state.picker_ui.header.config = render.header;
    if let Some(preview_ui) = state.preview_ui.as_mut() {
        preview_ui.config = render.preview.clone();
    }

    // Refresh UI components for the new configuration
    state.picker_ui.query.set_prompt(None);
    state.picker_ui.results.set_dirty();
    state.picker_ui.header.init();
    state.picker_ui.status.init();
    state.footer_ui.init();

    // Request full Redraw of terminal
    let _ = state
        .event_controller
        .send(matchmaker::message::Event::Redraw);

    // Refresh the preview with the newly active styles and lens.
    crate::run::preview::refresh(state);

    let symlink_dest = paths::theme_path();
    match target_path {
        Some(path) => update_theme_symlink(&path, &symlink_dest)?,
        None => remove_theme_symlink(&symlink_dest)?,
    }

    Ok(())
}

/// Remove the persistent theme symlink if it exists.
pub fn remove_theme_symlink(symlink_dest: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(symlink_dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Resolve a theme name or path to a concrete file path.
pub fn resolve_theme_path(theme_spec: &str) -> PathBuf {
    let p = Path::new(theme_spec);
    if p.is_file() {
        return p.to_path_buf();
    }
    let in_dir = paths::themes_dir().join(format!("{theme_spec}.toml"));
    if in_dir.is_file() {
        return in_dir;
    }
    // Fall back to a materialized bundled theme so applying works even when
    // ~/.config/commandshell/themes is missing (the common case).
    if let Some(&(_, content)) = bundled_theme_entries()
        .iter()
        .find(|&&(n, _)| n == theme_spec)
    {
        let cache = paths::cache_dir().join("themes");
        let _ = std::fs::create_dir_all(&cache);
        let path = cache.join(format!("{theme_spec}.toml"));
        if std::fs::write(&path, content).is_ok() {
            return path;
        }
    }
    in_dir
}

/// Atomically create/update the symlink pointing to the selected theme.
pub fn update_theme_symlink(target: &Path, symlink_dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = symlink_dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    #[cfg(unix)]
    {
        let tmp = symlink_dest.with_extension("tmp.symlink");
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(target, &tmp)?;
        std::fs::rename(&tmp, symlink_dest)?;
    }

    #[cfg(not(unix))]
    {
        std::fs::copy(target, symlink_dest)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_themes_valid_partial_render_config() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let themes_dir = manifest_dir.join("assets/themes");
        assert!(themes_dir.is_dir(), "themes directory must exist");

        for entry in std::fs::read_dir(&themes_dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("toml") {
                let content = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("Failed to read {}: {e}", collapse_tilde(&path)));

                // Verify status is not configured on themes
                assert!(
                    !content.contains("[status]"),
                    "Theme {} must not configure status",
                    collapse_tilde(&path)
                );

                // Verify valid PartialRenderConfig and optional preview_styles
                let _res = parse_theme_content(&content)
                    .unwrap_or_else(|e| panic!("Failed to parse {}: {e}", collapse_tilde(&path)));
            }
        }
    }

    #[test]
    fn test_theme_view_population() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let themes_dir = manifest_dir.join("assets/themes");
        let view = theme_view(&themes_dir).unwrap();
        assert_eq!(view.id, THEME_VIEW_ID);
        assert!(!view.actions.is_empty());
        assert!(
            view.actions.contains_key(&NONE_THEME_NAME.to_string()),
            "Expected '{NONE_THEME_NAME}' theme option"
        );

        for item in view.actions.iter() {
            assert!(item.alias.is_empty(), "Theme alias should not be set");
            assert!(
                !item.desc.is_empty(),
                "Theme desc should be extracted from file comments"
            );
            match &item.kind {
                RunKind::Special(s) => {
                    assert!(
                        s.starts_with("theme: "),
                        "Expected 'theme: ' prefix, got: {s}"
                    );
                }
                other => panic!("Expected RunKind::Special, got: {other:?}"),
            }
        }

        // Non-existent themes dir still includes all bundled themes + none.
        let missing = manifest_dir.join("assets/themes/__nonexistent__");
        let bundled_view = theme_view(&missing).unwrap();
        assert_eq!(
            bundled_view.actions.len(),
            bundled_theme_entries().len() + 1
        );
    }
}
