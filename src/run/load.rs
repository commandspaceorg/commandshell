use cba::bath::collapse_tilde;

use crate::{
    alias::AliasOverrides,
    compile::{Id, Inclusion, SELF_ACTION_KEY, views::Views},
    view::{RunItem, RunView, RunViews},
};

impl RunViews {
    /// Build the run-time views from the compiled ones, then apply pinned aliases.
    pub fn from(views: Views) -> Self {
        Self::from_views(views, false)
    }

    /// Build the run-time views from the compiled ones, optionally revealing all hidden items.
    pub fn from_views(views: Views, show_all: bool) -> Self {
        let mut run_views = RunViews::new();
        // todo: filter out ignored inclusions

        let mut inclusions = Vec::new();
        for mut m in views.into_iter() {
            let incls = std::mem::take(&mut m.inclusions);
            if !incls.is_empty() {
                inclusions.push((m.id.to_string(), incls));
            }
            run_views.inner.insert_overwrite(RunView::new(m));
        }

        // Resolve every inclusion against the base views before any extension is added, so an
        // including view never contributes its own links as targets.
        let extensions: Vec<(String, Vec<RunItem>)> = inclusions
            .into_iter()
            .map(|(parent, incls)| {
                let items = incls
                    .into_iter()
                    .flat_map(|(target, incl)| inclusion_to_run_vec(target, incl, &run_views))
                    .collect();
                (parent, items)
            })
            .collect();
        for (parent, items) in extensions {
            if let Some(mut m) = run_views.inner.get_mut(&parent) {
                m.actions.extend(items); // todo: lowpri: log error on conflicts, which shouldn't happen
            }
        }

        if show_all {
            for mut m in run_views.inner.iter_mut() {
                for mut item in m.actions.iter_mut() {
                    item.visible = true;
                }
            }
        }

        let overrides =
            AliasOverrides::load(&crate::cli::paths::aliases_path()).unwrap_or_else(|e| {
                log::error!(
                    "Failed to load {}: {e}; running without pinned aliases",
                    collapse_tilde(&crate::cli::paths::aliases_path())
                );
                AliasOverrides::default()
            });
        run_views.apply_aliases(&overrides);

        run_views
    }
}

/// aliases are assigned later in [`crate::alias::assign_aliases`]
fn inclusion_to_run_vec(target: Id, incl: Inclusion, run_views: &RunViews) -> Vec<RunItem> {
    let mut result = Vec::new();
    let target_name = target.to_string();
    let cached_m = run_views.inner.get(&target_name);
    for (action, rename) in incl.actions {
        if action == SELF_ACTION_KEY {
            let name = if rename.is_empty() {
                target_name.clone()
            } else {
                rename
            };
            let desc = cached_m.map(|x| x.desc.clone()).unwrap_or_default();
            result.push(RunItem::new_view(name, desc, target_name.clone()));
        } else {
            let Some(target_action) = cached_m.and_then(|x| x.actions.get(&action)) else {
                continue;
            };
            let name = if rename.is_empty() {
                action.clone()
            } else {
                rename
            };
            let desc = target_action.desc.clone();

            result.push(RunItem::new_link(name, desc, target_name.clone(), action));
        }
    }

    result
}
