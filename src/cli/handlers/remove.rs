//! Pruning local view configs when a remote action is removed.

use std::path::Path;

use anyhow::Result;
use cba::bath::collapse_tilde;
use toml_edit::{DocumentMut, Item, TableLike, Value};

use crate::cli::config::{REMOTE_VIEW_ID, VIEW_FILENAME};

/// Prune `[[include]] view = "remote"` references to any ID in `action_ids` across `local_dir`.
/// An entry left without actions is dropped; the implicit `remote` view itself always exists.
pub(super) fn prune_remote_includes(local_dir: &Path, action_ids: &[String]) -> Result<usize> {
    if action_ids.is_empty() {
        return Ok(0);
    }
    prune_remote_includes_where(local_dir, |id| action_ids.iter().any(|a| a == id))
}

/// Prune `[[include]] view = "remote"` references whose action ID is not in `available_ids`.
pub(super) fn prune_missing_remote_includes(
    local_dir: &Path,
    available_ids: &[String],
) -> Result<usize> {
    prune_remote_includes_where(local_dir, |id| !available_ids.iter().any(|a| a == id))
}

fn prune_remote_includes_where<F>(local_dir: &Path, should_prune: F) -> Result<usize>
where
    F: Fn(&str) -> bool,
{
    if !local_dir.is_dir() {
        return Ok(0);
    }
    let mut stack = vec![local_dir.to_path_buf()];
    let mut modified_files = 0usize;

    while let Some(dir) = stack.pop() {
        let Some(entries) = std::fs::read_dir(&dir).ok() else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() && name == VIEW_FILENAME {
                if prune_remote_includes_in_file(&path, &should_prune)? {
                    modified_files += 1;
                }
            }
        }
    }
    Ok(modified_files)
}

fn prune_remote_includes_in_file<F>(path: &Path, should_prune: &F) -> Result<bool>
where
    F: Fn(&str) -> bool,
{
    let raw = std::fs::read_to_string(path)?;
    let std::result::Result::Ok(mut doc) = raw.parse::<DocumentMut>() else {
        return Ok(false);
    };

    if let Some(actions) = doc.get("actions").and_then(Item::as_table_like) {
        for (key, val) in actions.iter() {
            let Some(remote_ref) = val
                .get("cmd")
                .and_then(Item::as_str)
                .and_then(|s| s.strip_prefix('@'))
            else {
                continue;
            };
            if should_prune(remote_ref) {
                let _ = cliclack::log::warning(format!(
                    "{}: [actions.{key}] still binds cmd = \"@{remote_ref}\"",
                    collapse_tilde(&path)
                ));
            }
        }
    }

    let Some(include) = doc.get_mut("include") else {
        return Ok(false);
    };

    let mut changed = false;
    let mut kept_any = false;
    if let Some(includes) = include.as_array_of_tables_mut() {
        for mut entry in std::mem::take(includes) {
            if keep_include(&mut entry, should_prune, &mut changed) {
                includes.push(entry);
                kept_any = true;
            }
        }
    } else if let Some(includes) = include.as_value_mut().and_then(Value::as_array_mut) {
        for mut entry in std::mem::take(includes) {
            let keep = match entry.as_inline_table_mut() {
                Some(tbl) => keep_include(tbl, should_prune, &mut changed),
                None => true,
            };
            if keep {
                includes.push(entry);
                kept_any = true;
            }
        }
    } else {
        return Ok(false);
    }

    if !changed {
        return Ok(false);
    }
    if !kept_any {
        doc.as_table_mut().remove("include");
    }

    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())?;
    #[cfg(windows)]
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)?;
    Ok(true)
}

fn keep_include<F>(entry: &mut dyn TableLike, should_prune: &F, changed: &mut bool) -> bool
where
    F: Fn(&str) -> bool,
{
    let target = entry
        .get("view")
        .or_else(|| entry.get("mod"))
        .and_then(Item::as_str);
    if target != Some(REMOTE_VIEW_ID) {
        return true;
    }

    let flat = entry.get("flat").and_then(Item::as_bool).unwrap_or(false);

    let key_name = if entry.contains_key("actions") {
        "actions"
    } else if entry.contains_key("action") {
        "action"
    } else {
        return true;
    };

    let mut became_empty = false;
    match entry.get_mut(key_name) {
        Some(Item::Value(Value::String(s))) if should_prune(s.value()) => {
            *changed = true;
            became_empty = true;
        }
        Some(Item::Value(Value::Array(arr))) => {
            let before = arr.len();
            arr.retain(|v| !v.as_str().is_some_and(should_prune));
            if arr.len() != before {
                *changed = true;
                became_empty = arr.is_empty();
            }
        }
        Some(item) => {
            if let Some(names) = item.as_table_like_mut() {
                let remove_keys: Vec<String> = names
                    .iter()
                    .map(|(key, _)| key.to_string())
                    .filter(|id| should_prune(id))
                    .collect();
                let mut removed_any = false;
                for id in &remove_keys {
                    if names.remove(id).is_some() {
                        removed_any = true;
                    }
                }
                if removed_any {
                    *changed = true;
                    became_empty = names.is_empty();
                }
            }
        }
        None => {}
    }

    if became_empty {
        entry.remove(key_name);
        return flat;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: &str = r#"# top comment
desc = "my view"

# keep this binding
[actions.clean]
cmd = "git clean"

[[include]]
view = "other"

[[include]]
view = "remote"
actions = { git-branch-clean = "clean branches", other = "" }
"#;

    const SOLO: &str = r#"[[include]]
view = "other"

[[include]]
view = "remote"
actions = ["git-branch-clean"]
"#;

    fn prune(contents: &str) -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(VIEW_FILENAME);
        std::fs::write(&path, contents).unwrap();
        let removed = ["git-branch-clean".to_string()];
        let edited =
            prune_remote_includes_in_file(&path, &|id| removed.iter().any(|a| a == id)).unwrap();
        edited.then(|| std::fs::read_to_string(&path).unwrap())
    }

    #[test]
    fn prune_edits_only_remote_includes() {
        let pruned = prune(VIEW).expect("dangling remote include should be edited");
        assert!(pruned.contains("# top comment"));
        assert!(pruned.contains("# keep this binding"));
        assert!(pruned.contains("view = \"other\""));
        assert!(!pruned.contains("git-branch-clean"));
        assert!(pruned.contains("other = \"\""));
        let reparsed = pruned
            .parse::<toml::Table>()
            .expect("pruned file stays valid TOML");
        let kept = &reparsed["include"].as_array().unwrap()[1]["actions"]["other"];
        assert_eq!(kept.as_str(), Some(""));

        let pruned = prune(SOLO).expect("an emptied remote include should be dropped");
        assert!(!pruned.contains("view = \"remote\""));
        assert!(pruned.contains("view = \"other\""));

        assert!(prune("# nothing to prune\n").is_none());
    }
}
