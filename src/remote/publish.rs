//! `commandshell publish --pr` helpers: fork, copy, commit and open the PR.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use cba::bath::collapse_tilde;

use crate::remote::manifest::{ActionManifest, RegistryIndex, validate_rel_file};

/// Rejects publishing a version older than the currently published one.
///
/// `existing` is the published version, `new` the candidate version. Missing
/// versions are allowed when the action has never declared one, but dropping a
/// declared version is treated as a regression. Versions must be valid semver.
pub fn check_publish_version(id: &str, existing: Option<&str>, new: Option<&str>) -> Result<()> {
    let parsed_new = match new {
        Some(raw) => Some(semver::Version::parse(raw).with_context(|| {
            format!("action '{id}' has invalid version '{raw}' (expected semver, e.g. 1.2.3)")
        })?),
        None => None,
    };
    let Some(existing_raw) = existing else {
        return Ok(());
    };
    let existing_version = semver::Version::parse(existing_raw).with_context(|| {
        format!("published action '{id}' has invalid version '{existing_raw}' (expected semver)")
    })?;
    let Some(new_version) = parsed_new else {
        bail!(
            "refusing to publish action '{id}' without a version: published version is {existing_raw}"
        );
    };
    if new_version < existing_version {
        bail!(
            "refusing to publish older version {new_version} for action '{id}': published version is {existing_raw}"
        );
    }
    Ok(())
}

fn load_baseline_manifest_version(id: &str, manifest_path: &Path) -> Result<Option<String>> {
    let manifest = ActionManifest::load(manifest_path)?;
    if let Some(ref mid) = manifest.id
        && mid != id
    {
        bail!(
            "baseline manifest {} has id '{mid}', expected '{id}'",
            collapse_tilde(manifest_path)
        );
    }
    Ok(manifest.version)
}

fn looks_like_actions_container(dir: &Path) -> bool {
    if dir.join("actions").is_dir()
        || dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "actions")
    {
        return true;
    }
    fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.path().join("action.toml").is_file())
    })
}

/// Resolves the published version of `id` from a baseline path (`index.json`,
/// `action.toml`, an action folder, or an `actions/` / repo root directory).
/// Returns `None` when a baseline index or actions directory does not contain `id`.
pub fn baseline_version_from_path(id: &str, baseline: &Path) -> Result<Option<String>> {
    if !baseline.exists() {
        bail!(
            "baseline path '{}' does not exist",
            collapse_tilde(baseline)
        );
    }
    if baseline.is_file() {
        let is_json = baseline
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        if is_json {
            let body = fs::read_to_string(baseline).with_context(|| {
                format!("failed to read baseline index {}", collapse_tilde(baseline))
            })?;
            let index: RegistryIndex = serde_json::from_str(&body).with_context(|| {
                format!(
                    "failed to parse baseline index {}",
                    collapse_tilde(baseline)
                )
            })?;
            return Ok(index.find_action(id).and_then(|a| a.version.clone()));
        }
        return load_baseline_manifest_version(id, baseline);
    }
    let direct_manifest = baseline.join("action.toml");
    if direct_manifest.is_file() {
        let folder_id = baseline
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if folder_id != id {
            bail!(
                "baseline folder '{}' does not match action id '{id}'",
                collapse_tilde(baseline)
            );
        }
        return load_baseline_manifest_version(id, &direct_manifest);
    }
    for candidate in [
        baseline.join(id).join("action.toml"),
        baseline.join("actions").join(id).join("action.toml"),
    ] {
        if candidate.is_file() {
            return load_baseline_manifest_version(id, &candidate);
        }
    }
    if !looks_like_actions_container(baseline) {
        bail!(
            "baseline directory '{}' has no action.toml or actions/ directory",
            collapse_tilde(baseline)
        );
    }
    Ok(None)
}

pub fn open_publish_pr(action_dir: &Path, id: &str, manifest: &ActionManifest) -> Result<String> {
    which::which("gh").context("GitHub CLI ('gh') is required for --pr")?;

    let auth_ok = std::process::Command::new("gh")
        .args(["auth", "status"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("failed to run 'gh auth status'")?
        .success();
    if !auth_ok {
        bail!("GitHub CLI is not authenticated; run 'gh auth login' first");
    }

    let tmp = tempfile::tempdir().context("failed to create temporary directory")?;
    let repo_dir = tmp.path().join("repo");
    run_checked(
        std::process::Command::new("gh")
            .args([
                "repo",
                "fork",
                "commandspaceorg/actions",
                "--clone",
                "--remote=true",
                "--",
            ])
            .arg(&repo_dir)
            .current_dir(tmp.path()),
        "gh repo fork",
    )?;

    run_checked(
        std::process::Command::new("git")
            .args(["fetch", "upstream", "main"])
            .current_dir(&repo_dir),
        "git fetch upstream main",
    )?;

    let branch = format!("publish/{id}");
    run_checked(
        std::process::Command::new("git")
            .args(["checkout", "-B", &branch, "upstream/main"])
            .current_dir(&repo_dir),
        "git checkout",
    )?;

    let dest_dir = repo_dir.join("actions").join(id);
    let is_update = dest_dir.exists();
    if is_update {
        let existing_manifest_path = dest_dir.join("action.toml");
        let existing_version = if existing_manifest_path.is_file() {
            ActionManifest::load(&existing_manifest_path)?.version
        } else {
            None
        };
        check_publish_version(id, existing_version.as_deref(), manifest.version.as_deref())?;
    }
    if is_update {
        fs::remove_dir_all(&dest_dir)
            .with_context(|| format!("failed to clear {}", collapse_tilde(&dest_dir)))?;
    }
    copy_dir_recursive(action_dir, &dest_dir, "")?;

    let rel_action = format!("actions/{id}");
    run_checked(
        std::process::Command::new("git")
            .args(["add", "--", &rel_action])
            .current_dir(&repo_dir),
        "git add",
    )?;

    let status_out = std::process::Command::new("git")
        .args(["status", "--porcelain", "--", &rel_action])
        .current_dir(&repo_dir)
        .output()
        .context("failed to run git status")?;
    if status_out.stdout.is_empty() {
        bail!("no changes to publish for action '{id}'");
    }

    let verb = if is_update { "update" } else { "add" };
    let commit_msg = format!("feat(actions): {verb} {id}");
    run_checked(
        std::process::Command::new("git")
            .args(["commit", "-m", &commit_msg])
            .current_dir(&repo_dir),
        "git commit",
    )?;

    run_checked(
        std::process::Command::new("git")
            .args(["push", "-u", "origin", &branch, "--force-with-lease"])
            .current_dir(&repo_dir),
        "git push",
    )?;

    let owner_out = run_checked(
        std::process::Command::new("gh").args(["api", "user", "-q", ".login"]),
        "gh api user",
    )?;
    let owner = String::from_utf8_lossy(&owner_out.stdout)
        .trim()
        .to_string();
    let head_spec = format!("{owner}:{branch}");

    let title = if is_update {
        format!("Update action: {id}")
    } else {
        format!("Add action: {id}")
    };
    let mut body = format!("Submits `{id}`");
    if let Some(v) = &manifest.version {
        body.push_str(&format!(" (v{v})"));
    }
    if !manifest.desc.is_empty() {
        body.push_str(&format!("\n\n{}", manifest.desc));
    }

    let pr_out = run_checked(
        std::process::Command::new("gh")
            .args([
                "pr",
                "create",
                "--repo",
                "commandspaceorg/actions",
                "--base",
                "main",
                "--head",
                &head_spec,
                "--title",
                &title,
                "--body",
                &body,
            ])
            .current_dir(&repo_dir),
        "gh pr create",
    )?;

    Ok(String::from_utf8_lossy(&pr_out.stdout).trim().to_string())
}

fn run_checked(cmd: &mut std::process::Command, label: &str) -> Result<std::process::Output> {
    let out = cmd
        .output()
        .with_context(|| format!("failed to execute {label}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        bail!("{label} failed: {}{}", stderr.trim(), stdout.trim());
    }
    Ok(out)
}

fn copy_dir_recursive(src: &Path, dst: &Path, rel_prefix: &str) -> Result<()> {
    fs::create_dir_all(dst).with_context(|| format!("failed to create {}", collapse_tilde(dst)))?;
    for entry in
        fs::read_dir(src).with_context(|| format!("failed to read {}", collapse_tilde(src)))?
    {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let name_str = name
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("non-UTF-8 filename in {}", collapse_tilde(src)))?;
        let rel = if rel_prefix.is_empty() {
            name_str.to_string()
        } else {
            format!("{rel_prefix}/{name_str}")
        };
        validate_rel_file(&rel)?;

        let ft = entry.file_type()?;
        let src_path = entry.path();
        if ft.is_symlink() {
            bail!(
                "symlinks are not allowed in published actions: {}",
                collapse_tilde(&src_path)
            );
        }
        let dst_path = dst.join(&name);
        if ft.is_dir() {
            copy_dir_recursive(&src_path, &dst_path, &rel)?;
        } else if ft.is_file() {
            fs::copy(&src_path, &dst_path).with_context(|| {
                format!(
                    "failed to copy {} to {}",
                    collapse_tilde(&src_path),
                    collapse_tilde(&dst_path)
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_version_forbids_downgrades_and_version_removal() {
        assert!(check_publish_version("foo", Some("1.2.3"), Some("1.2.3")).is_ok());
        assert!(check_publish_version("foo", Some("1.2.3"), Some("1.3.0")).is_ok());
        assert!(check_publish_version("foo", None, Some("0.1.0")).is_ok());
        assert!(check_publish_version("foo", None, None).is_ok());

        let older = check_publish_version("foo", Some("1.2.3"), Some("1.2.2")).unwrap_err();
        let msg = older.to_string();
        assert!(msg.contains("1.2.2") && msg.contains("1.2.3"), "{msg}");

        let prerelease = check_publish_version("foo", Some("1.0.0"), Some("1.0.0-rc.1"));
        assert!(prerelease.is_err());

        let missing = check_publish_version("foo", Some("0.1.0"), None).unwrap_err();
        assert!(missing.to_string().contains("0.1.0"));
    }

    #[test]
    fn publish_version_requires_valid_semver() {
        assert!(check_publish_version("foo", None, Some("not-a-version")).is_err());
        assert!(check_publish_version("foo", Some("legacy"), Some("1.0.0")).is_err());
    }

    #[test]
    fn baseline_version_resolves_index_and_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        let foo_dir = root.join("foo");
        fs::create_dir_all(&foo_dir).unwrap();
        let direct_toml = foo_dir.join("action.toml");
        fs::write(
            &direct_toml,
            "desc = \"d\"\ncmd = \"echo\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        assert_eq!(
            baseline_version_from_path("foo", &direct_toml)
                .unwrap()
                .as_deref(),
            Some("1.0.0")
        );
        assert_eq!(
            baseline_version_from_path("foo", &foo_dir)
                .unwrap()
                .as_deref(),
            Some("1.0.0")
        );
        assert!(baseline_version_from_path("other", &foo_dir).is_err());

        let repo_root = root.join("repo");
        let nested = repo_root.join("actions").join("bar");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            nested.join("action.toml"),
            "desc = \"d\"\ncmd = \"echo\"\nversion = \"2.1.0\"\n",
        )
        .unwrap();
        assert_eq!(
            baseline_version_from_path("bar", &repo_root)
                .unwrap()
                .as_deref(),
            Some("2.1.0")
        );
        assert_eq!(
            baseline_version_from_path("missing", &repo_root).unwrap(),
            None
        );

        let wrong_dir = root.join("wrong");
        fs::create_dir_all(&wrong_dir).unwrap();
        assert!(baseline_version_from_path("bar", &wrong_dir).is_err());

        let index_path = root.join("index.json");
        fs::write(
            &index_path,
            r#"{"schema_version":1,"actions":[{"id":"bar","desc":"d","version":"3.0.0","kind":"cmd","sha256":"abc"}]}"#,
        )
        .unwrap();
        assert_eq!(
            baseline_version_from_path("bar", &index_path)
                .unwrap()
                .as_deref(),
            Some("3.0.0")
        );
        assert_eq!(
            baseline_version_from_path("missing", &index_path).unwrap(),
            None
        );
        assert!(baseline_version_from_path("bar", &root.join("nope")).is_err());
    }
}
