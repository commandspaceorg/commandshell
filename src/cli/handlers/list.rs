//! View loading and JSON summaries for `commandshell list`.

use anyhow::{Result, bail};

use crate::{
    cli::config::cfg, compile::views::Views, errors::ScanReport, remote::manifest::RemoteManifest,
    scan::collect_views_into, shell::ShellKind,
};

/// The compiled views, falling back to scanning when nothing has been compiled yet.
pub(super) fn load_listed_views(kind: ShellKind, allow_fallback: bool) -> Result<Views> {
    let cache_path = cfg().views_cache_path_for(kind);
    if !allow_fallback || cache_path.is_file() {
        let mut views = Views::load_cache(&cache_path)?;
        if allow_fallback {
            let remote_manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
            let mut report = ScanReport::default();
            views.insert_remote_manifest(&cfg().remote_dir, &remote_manifest, &mut report);
        }
        return Ok(views);
    }

    cba::BOGGER::paused(|| -> Result<Views> {
        let mut views = Views::new();
        let mut report = ScanReport::default();

        if cfg().local_dir.is_dir() {
            collect_views_into(
                &cfg().local_dir,
                &mut views,
                &mut report,
                kind.dialect(),
                &cfg().postprocessors,
                false,
            );
        }

        let remote_manifest = RemoteManifest::load(&cfg().remote_manifest_path())?;
        views.insert_remote_manifest(&cfg().remote_dir, &remote_manifest, &mut report);
        views.resolve_remote_refs(&cfg().remote_dir, &remote_manifest, &mut report);

        if !report.is_empty() {
            bail!("{report}");
        }

        Ok(views)
    })
}

/// Summarizes every view for the settings UI.
pub(super) fn view_summaries(views: &Views) -> Result<Vec<serde_json::Value>> {
    let remote_manifest = RemoteManifest::load(&cfg().remote_manifest_path()).unwrap_or_default();
    let mut sorted: Vec<_> = views.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));

    let mut summaries = Vec::new();
    for m in sorted {
        let is_remote_view = m.is_remote();
        let source = if is_remote_view { "remote" } else { "local" };

        let primary_path = m
            .paths
            .first()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let mut actions: Vec<_> = m
            .actions
            .iter()
            .filter(|ac| !ac.id.lib() && !ac.variant.is_skip())
            .collect();
        actions.sort_by(|a, b| a.id.cmp(&b.id));

        let actions: Vec<_> = actions
            .into_iter()
            .map(|ac| {
                let resolved = if is_remote_view {
                    remote_manifest.resolve_action(&ac.id.1)
                } else {
                    None
                };
                let remote_meta = resolved.as_ref().map(|r| r.entry);
                let pack_id = resolved.as_ref().and_then(|r| r.sub.map(|_| r.entry_id));
                let display_name = resolved
                    .as_ref()
                    .map(|r| r.display_name())
                    .unwrap_or(&ac.id.1);
                let notes = resolved
                    .as_ref()
                    .map(|r| r.entry.notes.as_str())
                    .unwrap_or("");
                serde_json::json!({
                    "id": ac.id.1,
                    "name": display_name,
                    "pack": pack_id,
                    "desc": ac.desc,
                    "notes": notes,
                    "visible": ac.is_visible(),
                    "tags": ac.tags,
                    "remote_ref": (!ac.remote_ref.is_empty()).then_some(&ac.remote_ref),
                    "version": remote_meta.and_then(|r| r.version.clone()),
                    "is_official": remote_meta.map(|r| r.is_official()),
                    "source": remote_meta.and_then(|r| r.source.clone()),
                    "sha256": remote_meta.map(|r| r.sha256.clone()),
                })
            })
            .collect();

        summaries.push(serde_json::json!({
            "id": m.id.to_string(),
            "short": m.short,
            "desc": m.desc,
            "visible": m.is_visible(),
            "source": source,
            "path": primary_path,
            "actions": actions,
        }));
    }

    Ok(summaries)
}

/// Drops non-visible actions and empty views (other than `main`).
pub(super) fn retain_visible(views: &mut Views) {
    let mut hidden_views = Vec::new();
    for mut view in views.iter_mut() {
        view.actions.retain(|ac| ac.is_visible());
        if !view.is_visible() {
            hidden_views.push(view.id.clone());
        }
    }
    for id in hidden_views {
        views.inner.remove(&id);
    }
}
