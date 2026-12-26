//! Registry action resolution and installation used by `download` / `update`.

use std::collections::HashSet;
use std::fs;
use std::io::{Cursor, Read};

use anyhow::{Context, Result, bail};
use cba::bath::collapse_tilde;
use cba::bs::set_executable;
use zip::ZipArchive;

use crate::cli::config::cfg;
use crate::remote::{
    findings::{
        DependencyReport, SubActionCheck, evaluate_action_conditions, evaluate_pack_members,
    },
    install_plan::DownloadCheckReport,
    manifest::{
        ActionConditions, ActionManifest, InstalledRemoteAction, OFFICIAL_REPO, RegistryAction,
        RegistryActionKind, RemoteManifest, script_entry, sha256_hex, validate_action_id,
        validate_rel_file,
    },
    network_utils::{fetch_bytes, fetch_registry_index, is_official_url},
};

/// Resolved payload ready to be written into `~/.commandshell/remote/`.
pub struct PreparedAction {
    pub id: String,
    pub report: DownloadCheckReport,
    pub entry: InstalledRemoteAction,
    /// `(relative_path_inside_action_dir, bytes)` extracted from the action archive.
    files: Vec<(String, Vec<u8>)>,
    pub conditions: ActionConditions,
}

impl PreparedAction {
    /// Re-evaluates the entry's own conditions plus every pack member's.
    pub fn check_dependencies(&self) -> (DependencyReport, Vec<SubActionCheck>) {
        (
            evaluate_action_conditions(&self.conditions),
            evaluate_pack_members(&self.id, &self.entry.manifest),
        )
    }
}

pub fn prepare_from_catalog(id: &str, refresh: bool) -> Result<PreparedAction> {
    validate_action_id(id)?;
    let index = fetch_registry_index(
        &cfg().registry_url,
        &cfg().registry_cache_path(),
        &cfg().registry_etag_path(),
        refresh,
    )?;
    let action = index
        .find_action(id)
        .ok_or_else(|| {
            anyhow::anyhow!("action '{id}' not found in registry {}", cfg().registry_url)
        })?
        .clone();

    prepare_registry_action(&action)
}

fn registry_asset_url(registry_url: &str, rel_path: &str) -> String {
    if rel_path.starts_with("http://") || rel_path.starts_with("https://") {
        return rel_path.to_string();
    }
    let base = registry_url
        .rsplit_once('/')
        .map(|(b, _)| b)
        .unwrap_or(registry_url);
    format!("{base}/{}", rel_path.trim_start_matches('/'))
}

fn manifest_kind(manifest: &ActionManifest) -> RegistryActionKind {
    if manifest.is_pack() {
        RegistryActionKind::Pack
    } else if script_entry(&manifest.cmd).is_some() {
        RegistryActionKind::Script
    } else {
        RegistryActionKind::Cmd
    }
}

fn extract_action_archive(action_id: &str, archive_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut archive = ZipArchive::new(Cursor::new(archive_bytes))
        .with_context(|| format!("invalid action archive for '{action_id}'"))?;
    let mut files = Vec::with_capacity(archive.len());
    let mut seen = HashSet::with_capacity(archive.len());

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .with_context(|| format!("failed to read action archive for '{action_id}'"))?;
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() || !entry.is_file() {
            bail!("action archive for '{action_id}' contains a non-regular file");
        }
        if entry.compression() != zip::CompressionMethod::Stored {
            bail!("action archive for '{action_id}' uses unsupported compression");
        }
        let rel = entry
            .name()
            .with_context(|| format!("action archive for '{action_id}' has an invalid name"))?
            .into_owned();
        validate_rel_file(&rel)
            .with_context(|| format!("action archive for '{action_id}' has invalid path"))?;
        if !seen.insert(rel.clone()) {
            bail!("action archive for '{action_id}' contains duplicate path '{rel}'");
        }

        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .with_context(|| format!("failed to extract '{rel}' from action '{action_id}'"))?;
        files.push((rel, bytes));
    }

    if files.is_empty() {
        bail!("action archive for '{action_id}' is empty");
    }
    Ok(files)
}

pub fn prepare_registry_action(action: &RegistryAction) -> Result<PreparedAction> {
    validate_action_id(&action.id)?;
    if action.sha256.is_empty() {
        bail!(
            "registry entry for action '{}' is missing sha256",
            action.id
        );
    }

    let resolved_url =
        registry_asset_url(&cfg().registry_url, &format!("actions/{}.zip", action.id));
    let archive_bytes = fetch_bytes(&resolved_url)?;
    let sha256 = sha256_hex(&archive_bytes);
    if sha256 != action.sha256 {
        bail!(
            "sha256 mismatch for action '{}': expected {}, got {sha256}",
            action.id,
            action.sha256
        );
    }

    let fetched_files = extract_action_archive(&action.id, &archive_bytes)?;
    let manifest_bytes = fetched_files
        .iter()
        .find(|(rel, _)| rel == "action.toml")
        .map(|(_, bytes)| bytes.as_slice())
        .ok_or_else(|| {
            anyhow::anyhow!("action archive for '{}' is missing action.toml", action.id)
        })?;
    let manifest_text = std::str::from_utf8(manifest_bytes)
        .with_context(|| format!("action '{}' has non-UTF-8 action.toml", action.id))?;
    let mut manifest: ActionManifest = toml::from_str(manifest_text)
        .with_context(|| format!("failed to parse action.toml for action '{}'", action.id))?;
    if let Some(manifest_id) = manifest.id.as_deref()
        && manifest_id != action.id
    {
        bail!("action '{}' archive declares id '{manifest_id}'", action.id);
    }
    manifest.validate(&action.id)?;

    let available: HashSet<&str> = fetched_files.iter().map(|(rel, _)| rel.as_str()).collect();
    for entry in manifest.script_entries() {
        validate_rel_file(entry)?;
        if !available.contains(entry) {
            bail!(
                "action '{}' references missing script file '{entry}'",
                action.id
            );
        }
    }
    for help in manifest.help_files() {
        let rel = help.to_str().ok_or_else(|| {
            anyhow::anyhow!(
                "action '{}' has non-UTF-8 help file path '{}'",
                action.id,
                help.display()
            )
        })?;
        validate_rel_file(rel)?;
        if !available.contains(rel) {
            bail!(
                "action '{}' references missing help file '{rel}'",
                action.id
            );
        }
    }

    let kind = manifest_kind(&manifest);
    if kind != action.kind {
        bail!(
            "action '{}' archive declares kind '{}', registry index says '{}'",
            action.id,
            kind.as_str(),
            action.kind.as_str()
        );
    }
    let exec_preview = match kind {
        RegistryActionKind::Pack => manifest
            .actions
            .iter()
            .map(|(sub_id, sub)| format!("{sub_id}: {}", sub.cmd))
            .collect::<Vec<_>>()
            .join("\n"),
        RegistryActionKind::Script => {
            let entry = script_entry(&manifest.cmd).ok_or_else(|| {
                anyhow::anyhow!(
                    "action '{}' has script kind without an @entrypoint",
                    action.id
                )
            })?;
            let entry_bytes = fetched_files
                .iter()
                .find(|(rel, _)| rel == entry)
                .map(|(_, bytes)| bytes.as_slice())
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "action '{}' is missing script entrypoint '{entry}'",
                        action.id
                    )
                })?;
            String::from_utf8_lossy(entry_bytes).into_owned()
        }
        RegistryActionKind::Cmd => manifest.cmd.clone(),
    };

    let remote_manifest = RemoteManifest::load(&cfg().remote_manifest_path()).unwrap_or_default();
    let existing = remote_manifest.actions.get(&action.id);
    let already_installed = existing.is_some();
    let installed_version = existing.and_then(|e| e.version.clone());

    let deps = evaluate_action_conditions(&manifest.conditions);
    let all_green = !deps.is_incompatible() && !deps.has_missing_required();
    let report = DownloadCheckReport {
        id: action.id.clone(),
        name: manifest.name.clone(),
        desc: manifest.desc.clone(),
        notes: manifest.notes.clone(),
        version: manifest.version.clone(),
        authors: manifest.authors.clone(),
        license: manifest.license.clone(),
        tags: manifest.tags.clone(),
        is_official: is_official_url(&resolved_url),
        official_repo: OFFICIAL_REPO.to_string(),
        resolved_url,
        exec_kind: kind.as_str().to_string(),
        exec_preview,
        sha256: sha256.clone(),
        opts: manifest.opts.clone(),
        already_installed,
        installed_version,
        sub_actions: evaluate_pack_members(&action.id, &manifest),
        dependencies: deps,
        all_green,
    };

    manifest.id = None;
    let conditions = manifest.conditions.clone();
    let entry = InstalledRemoteAction {
        manifest,
        sha256,
        source: None,
    };
    Ok(PreparedAction {
        id: action.id.clone(),
        report,
        entry,
        files: fetched_files,
        conditions,
    })
}

pub fn commit_prepared_action(prepared: &PreparedAction) -> Result<()> {
    let mut manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
    let actions_root = cfg().remote_actions_dir();
    let action_dir = actions_root.join(&prepared.id);
    let tmp_dir = actions_root.join(format!(".{}.tmp", prepared.id));

    if tmp_dir.symlink_metadata().is_ok() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    if !prepared.files.is_empty() {
        let entry_rels: HashSet<&str> = prepared.entry.script_entries().into_iter().collect();
        for (rel, bytes) in &prepared.files {
            let dest = tmp_dir.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&dest, bytes)
                .with_context(|| format!("failed to write {}", collapse_tilde(&dest)))?;
            if entry_rels.contains(rel.as_str()) {
                set_executable(&dest).map_err(|e| {
                    anyhow::anyhow!("failed to chmod +x {}: {e}", collapse_tilde(&dest))
                })?;
            }
        }
        if let std::result::Result::Ok(meta) = action_dir.symlink_metadata() {
            if meta.is_dir() && !meta.file_type().is_symlink() {
                fs::remove_dir_all(&action_dir)
                    .with_context(|| format!("failed to clear {}", collapse_tilde(&action_dir)))?;
            } else {
                fs::remove_file(&action_dir)
                    .with_context(|| format!("failed to remove {}", collapse_tilde(&action_dir)))?;
            }
        }
        fs::rename(&tmp_dir, &action_dir).with_context(|| {
            format!(
                "failed to install {} to {}",
                collapse_tilde(&tmp_dir),
                collapse_tilde(&action_dir)
            )
        })?;
    } else if let std::result::Result::Ok(meta) = action_dir.symlink_metadata() {
        if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&action_dir)
                .with_context(|| format!("failed to clear {}", collapse_tilde(&action_dir)))?;
        } else {
            fs::remove_file(&action_dir)
                .with_context(|| format!("failed to remove {}", collapse_tilde(&action_dir)))?;
        }
    }

    manifest
        .actions
        .insert(prepared.id.clone(), prepared.entry.clone());
    manifest.save(&cfg().remote_manifest_path())?;
    Ok(())
}
