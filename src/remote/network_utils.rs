//! HTTP helpers for fetching the online registry index and raw action manifests/scripts.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use cba::bath::collapse_tilde;

use super::manifest::{OFFICIAL_REPO, RegistryIndex, official_registry_index_url, site_url};

/// Returns `true` when `url` points to the official registry or repository.
pub fn is_official_url(url: &str) -> bool {
    let trimmed = url.trim().trim_end_matches('/');
    let base = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let registry_index = official_registry_index_url();
    let registry_prefix = format!("{}/registry/", site_url());
    base == OFFICIAL_REPO
        || base.starts_with(&format!("{OFFICIAL_REPO}/"))
        || base == registry_index
        || base.starts_with(&registry_prefix)
        || base.starts_with("https://commandspaceorg.github.io/commandshell-site/")
        || base.starts_with("https://raw.githubusercontent.com/commandspaceorg/actions/")
}

/// Converts a GitHub web `blob` URL to its `raw.githubusercontent.com` URL.
/// Other URLs are returned unchanged.
pub fn rewrite_github_blob_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
    {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 5 && parts[2] == "blob" {
            let user = parts[0];
            let repo = parts[1];
            let branch = parts[3];
            let path = parts[4..].join("/");
            return format!("https://raw.githubusercontent.com/{user}/{repo}/{branch}/{path}");
        }
    }
    trimmed.to_string()
}

/// Fetches raw bytes via HTTP GET.
pub fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
    let response = ureq::get(url)
        .call()
        .with_context(|| format!("failed to fetch {url}"))?;
    response
        .into_body()
        .read_to_vec()
        .with_context(|| format!("failed to read response body from {url}"))
}

/// Fetches `index.json` with HTTP `ETag` caching, falling back to the cached copy
/// on network errors unless `force_refresh` is set.
pub fn fetch_registry_index(
    index_url: &str,
    cache_path: &Path,
    etag_path: &Path,
    force_refresh: bool,
) -> Result<RegistryIndex> {
    if !is_official_url(index_url) {
        log::warn!(
            "Registry '{index_url}' is outside the official registry; actions will be marked unverified"
        );
    }
    let cached_etag = if !force_refresh {
        fs::read_to_string(etag_path)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let mut req = ureq::get(index_url);
    if let Some(etag) = &cached_etag {
        if cache_path.is_file() {
            req = req.header("If-None-Match", etag.as_str());
        }
    }

    match req.call() {
        Ok(response) => {
            if response.status() == 304 && cache_path.is_file() {
                return load_cached_index(cache_path);
            }

            let new_etag = response
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);

            let body = response
                .into_body()
                .read_to_string()
                .with_context(|| format!("failed to read registry index from {index_url}"))?;

            let index: RegistryIndex = serde_json::from_str(&body)
                .with_context(|| format!("failed to parse registry index from {index_url}"))?;

            if let Some(parent) = cache_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let tmp = cache_path.with_extension("json.tmp");
            if fs::write(&tmp, &body).is_ok() {
                #[cfg(windows)]
                let _ = fs::remove_file(cache_path);
                let _ = fs::rename(&tmp, cache_path);
            }
            if let Some(etag) = new_etag {
                let _ = fs::write(etag_path, etag);
            } else {
                let _ = fs::remove_file(etag_path);
            }

            Ok(index)
        }
        Err(err) => {
            if !force_refresh && cache_path.is_file() {
                log::warn!(
                    "failed to fetch registry index from {index_url} ({err}); using cached index"
                );
                load_cached_index(cache_path)
            } else {
                bail!("failed to fetch registry index from {index_url}: {err}");
            }
        }
    }
}

pub fn load_cached_index(cache_path: &Path) -> Result<RegistryIndex> {
    let body = fs::read_to_string(cache_path)
        .with_context(|| format!("failed to read cached index {}", collapse_tilde(cache_path)))?;
    serde_json::from_str(&body).with_context(|| {
        format!(
            "failed to parse cached index {}",
            collapse_tilde(cache_path)
        )
    })
}

/// Derives an action ID from a raw `.toml` URL's filename stem (e.g. `.../git-clean.toml` -> `git-clean`).
pub fn id_from_url(url: &str) -> Option<String> {
    let without_query = url.split(['?', '#']).next()?;
    let file = without_query.rsplit('/').next()?;
    let stem = file.strip_suffix(".toml").unwrap_or(file);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_github_blob_urls() {
        assert_eq!(
            rewrite_github_blob_url(
                "https://github.com/user/repo/blob/main/actions/git-clean.toml"
            ),
            "https://raw.githubusercontent.com/user/repo/main/actions/git-clean.toml"
        );
        assert_eq!(
            rewrite_github_blob_url("https://example.com/a.toml"),
            "https://example.com/a.toml"
        );
    }

    #[test]
    fn extracts_id_from_url() {
        assert_eq!(
            id_from_url("https://raw.githubusercontent.com/u/r/main/git-clean.toml?raw=1"),
            Some("git-clean".into())
        );
    }
}
