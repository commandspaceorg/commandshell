use std::collections::HashSet;
use std::collections::hash_map::Entry;
use std::path::Path;
use std::{collections::HashMap, path::PathBuf};

use cba::bait::TransformExt;
use cba::bath::collapse_tilde;
use cba::define_collection_wrapper;
use iddqd::{IdHashItem, IdHashMap, id_hash_map::RefMut, id_upcast};
use log::warn;
use serde::{Deserialize, Serialize};

use super::{
    actions::*,
    config::ConfigView,
    opts::{ActionOpt, from_opts_merged},
};
use crate::cli::config::{PostprocessorMap, REMOTE_VIEW_ID, VIEW_FILENAME, cfg};
use crate::compile::check::CollisionItem;
use crate::compile::inclusions::{Inclusion, SELF_ACTION_KEY};
use crate::compile::{Id, Inclusions};
use crate::conditions::FiltersOr;
use crate::errors::is_allowed::{self, INTERNAL_VIEW_SEP, VIEW_SEP};
use crate::errors::{ConfigError, ScanReport};
use crate::preview::HelpSource;
use crate::remote::manifest::{RemoteManifest, script_entry};
use crate::tags;

// ---- VIEW

#[derive(Serialize, Default, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
// depending on execution mode, should either run the command with an env var set, or print it, happens in the main loop
pub struct View {
    pub id: Id,
    pub actions: Actions,
    pub short: String,
    pub desc: String,
    pub ab: String,
    /// Included views <target_view, inclusion>.
    pub inclusions: Inclusions,

    // directories which define the view
    // help_files: Vec<PathBuf>, -> just check paths in order, duplicates are not checked!
    pub paths: Vec<PathBuf>,
    /// source files in the view
    pub sources: Vec<PathBuf>,

    pub settings: ViewSettings,
    pub envs: HashMap<String, String>,
    // invokes commandshell run <name>
    pub keys: Keybinds,

    #[serde(skip)]
    pub metadata_warnings: Vec<CollisionItem>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ViewSettings {
    #[serde(default = "default_auto_alias")]
    pub auto_alias: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            auto_alias: default_auto_alias(),
        }
    }
}

fn default_auto_alias() -> bool {
    cfg().compile.auto_alias
}

impl View {
    // ------------------------------- INITIALIZATION ------------------------------------
    pub fn new(id: Id, short: String, desc: String) -> Self {
        Self {
            actions: Actions::new(),
            id,
            short,
            desc,
            ..Default::default()
        }
    }

    /// Reads and parses `commandshell.toml` inside `config_dir`, returning `None` when the file is
    /// comment-only or fails to read/parse (recording diagnostics in `report`).
    pub fn read_config(config_dir: &Path, report: &mut ScanReport) -> Option<ConfigView> {
        let config_path = config_dir.join(VIEW_FILENAME);
        match std::fs::read_to_string(&config_path) {
            Ok(contents) => {
                let commented = contents
                    .lines()
                    .all(|line| line.trim_start().starts_with('#'));
                if commented {
                    return None;
                }
                match toml::from_str(&contents) {
                    Ok(new) => Some(new),
                    Err(e) => {
                        report.push(&config_path, "config", ConfigError::Toml(e).to_string());
                        None
                    }
                }
            }
            Err(e) => {
                report.push(&config_path, "config", ConfigError::Io(e).to_string());
                None
            }
        }
    }

    /// Merges a parsed `commandshell.toml` into this view, registering its `[actions]` with
    /// `default_visible` for actions that do not specify an explicit visibility opt.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_config(
        &mut self,
        mut new: ConfigView,
        config_dir: &Path,
        lib: bool,
        default_visible: bool,
        allow_overrides: bool,
        report: &mut ScanReport,
        procs: &PostprocessorMap,
    ) {
        let config_path = config_dir.join(VIEW_FILENAME);

        if let Some(ab) = new.ab {
            self.ab = ab;
        }

        if let Some(v) = new.short {
            if let Some(c) = v.chars().find(|c| !is_allowed::view_char(*c)) {
                report.push(
                    &config_path,
                    "config",
                    format!("invalid character '{c}' in view short '{v}'."),
                );
            }
            if !self.short.is_empty() && self.short != v {
                self.metadata_warnings.push(CollisionItem {
                    name: format!("{}.short", self.id),
                    first_origin: self.short.clone(),
                    second_origin: format!("{v} ({})", collapse_tilde(&config_path)),
                });
            }
            self.short = v;
        }

        if let Some(v) = new.desc {
            if !self.desc.is_empty() && self.desc != v {
                self.metadata_warnings.push(CollisionItem {
                    name: format!("{}.desc", self.id),
                    first_origin: self.desc.clone(),
                    second_origin: format!("{v} ({})", collapse_tilde(&config_path)),
                });
            }
            self.desc = v;
        }

        if let Some(v) = new.settings.auto_alias {
            self.settings.auto_alias = v;
        }

        if let Some(v) = new.keys.as_mut() {
            self.keys.append(v);
        }

        for (k, ca) in new.actions {
            if lib && k.0 == ActionType::Normal {
                report.push(
                    &config_path,
                    "config",
                    format!(
                        "Plain actions are not supported in lib-type views (Found {}).",
                        k.1
                    ),
                );
                continue;
            }

            let (ac, e) = Action::from_config_action(k, ca, &config_path, procs, default_visible);
            if let Some(e) = e {
                report.push(&config_path, "config", e.to_string());
            }
            if let Err(e) = self.actions.add_with_override(ac, allow_overrides) {
                report.push(&config_path, "config", e.to_string());
            }
        }

        for (name, incl) in new.include {
            // config inclusion targets are specified using the internal separator `/`
            // but this is not yet "valid" as it still needs to later be resolved in [`compute_inclusions`]
            match self.inclusions.entry(Id::new(name.clone())) {
                Entry::Vacant(vacant) => {
                    vacant.insert(incl);
                }
                Entry::Occupied(mut occupied) => {
                    occupied.get_mut().merge(incl, &name, &config_path, report)
                }
            };
            // flat inclusions are expanded later, inter-target and relative-self duplictates are checked there
        }

        if let Some(envs) = new.envs {
            self.envs.extend(envs); // we don't check for env conflicts
        }
    }

    pub fn update_or_conflict(&mut self, short: String, desc: String) {
        if !short.is_empty() && !self.short.is_empty() && self.short != short {
            self.metadata_warnings.push(CollisionItem {
                name: format!("{}.short", self.id),
                first_origin: self.short.clone(),
                second_origin: short,
            });
        } else if self.short.is_empty() {
            self.short = short;
        }

        if !desc.is_empty() && !self.desc.is_empty() && self.desc != desc {
            self.metadata_warnings.push(CollisionItem {
                name: format!("{}.desc", self.id),
                first_origin: self.desc.clone(),
                second_origin: desc,
            });
        } else if self.desc.is_empty() {
            self.desc = desc;
        }
    }

    // ----------------------- RETRIEVAL -----------------------------------------

    pub fn is_remote(&self) -> bool {
        self.id.as_str() == REMOTE_VIEW_ID
    }

    /// Whether this view appears in default view listings (`main` or any visible item/inclusion).
    pub fn is_visible(&self) -> bool {
        self.id.as_str() == "main"
            || self.actions.iter().any(|ac| ac.is_visible())
            || self
                .inclusions
                .values()
                .any(|incl| !incl.actions.is_empty())
    }

    pub fn resolve_action(&self, ak: &ActionKey) -> String {
        let ac = self.actions.get(ak).unwrap();
        if ac.opts.contains(&ActionOpt::NN) {
            return ak.1.clone();
        }
        let prefix = match ak.0 {
            ActionType::Normal => "",
            ActionType::Lib => "_",
        };

        format!(
            "{}{}",
            prefix,
            Self::resolve_action_impl(&ak.1, &self.id, &self.short)
        )
    }

    pub fn resolve_action_impl(action: &str, m_id: &str, short: &str) -> String {
        let view = if !short.is_empty() {
            short
        } else {
            &m_id.replace('/', VIEW_SEP)
        };

        let action_part = action.replace('/', VIEW_SEP);
        format!("{view}{VIEW_SEP}{action_part}")
    }

    // checks whether a given name is occupied
    pub fn contains_action(&self, name: &str) -> bool {
        self.actions.contains_key(&ActionKey::new(name.to_string()))
    }

    // ----------------------------------- DISPLAY ----------------------------------------------------
    fn show_list(
        &self,
        override_actions: Option<HashSet<ActionKey>>, // Actions which override a remote
        style: bool,
        sort: bool,
    ) -> String {
        let mut out = String::new();

        let mut actions: Vec<(&ActionKey, &Action)> =
            self.actions.iter().map(|a| (&a.id, a)).collect();
        if sort {
            actions.sort_by_key(|(id, _)| *id);
        }

        let inclusions = self.inclusions.iter_as(sort);

        // actions
        for (key, ac) in actions {
            let aliases = tags::values(&ac.tags, "alias").collect::<Vec<_>>();
            let mut line = render_name(&key.to_string(), &aliases.join(", "), style);

            if let Some(ref overrides) = override_actions
                && overrides.contains(key)
            {
                line.push_str(" ~");
            }
            out.push_str(&line);
            out.push('\n');
        }

        // inclusions
        for (target, incl) in inclusions {
            if let Some(self_rename) = incl.actions.get(SELF_ACTION_KEY) {
                let mut line = String::new();
                let display = Inclusion::resolved_name(target, self_rename);

                if target.as_str() != display {
                    line.push_str(display);

                    line.push_str(" (");
                    if style {
                        line.push_str("\x1b[1m"); // bold for view
                    }
                    line.push_str(target);
                    if style {
                        line.push_str("\x1b[0m");
                    }
                    line.push(')');
                } else {
                    if style {
                        line.push_str("\x1b[1m"); // bold for views
                    }
                    line.push_str(display);
                    if style {
                        line.push_str("\x1b[0m");
                    }
                }

                out.push_str(&line);
                out.push('\n');
            }

            for (action, rename) in &incl.actions {
                if action == SELF_ACTION_KEY {
                    continue;
                }
                let mut line = String::new();
                if style {
                    line.push_str("\x1b[3m"); // italic
                }
                line.push_str(Inclusion::resolved_name(action, rename));
                if style {
                    line.push_str("\x1b[0m");
                }

                line.push_str(" (");
                if style {
                    line.push_str("\x1b[1m"); // bold for view
                }
                line.push_str(target);
                if style {
                    line.push_str("\x1b[0m");
                }
                line.push(')');

                out.push_str(&line);
                out.push('\n');
            }
        }

        out
    }
}

// ---- VIEWS
define_collection_wrapper!(
    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    Views: IdHashMap<View>
);

pub const VIEWS_CACHE_SCHEMA_VERSION: u32 = 1;

/// On-disk cache wrapper for compiled views.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct TomlViews {
    #[serde(default)]
    pub schema_version: u32,
    pub views: Views,
}

impl TomlViews {
    pub fn new(views: Views) -> Self {
        Self {
            schema_version: VIEWS_CACHE_SCHEMA_VERSION,
            views,
        }
    }
}

impl Views {
    /// Loads the compiled views cache at `path`, or an empty set when absent.
    pub fn load_cache(path: &Path) -> anyhow::Result<Self> {
        if !path.is_file() {
            return Ok(Self::new());
        }
        let TomlViews {
            schema_version,
            mut views,
        } = cba::bo::load_type::<TomlViews, _>(path, |s| toml::from_str(s))?;
        if schema_version == 0 {
            for mut view in views.iter_mut() {
                for mut ac in view.actions.iter_mut() {
                    if matches!(&ac.help, HelpSource::Command(s) if s == "none") {
                        ac.help = HelpSource::None;
                    }
                }
            }
        }
        Ok(views)
    }
}

impl Views {
    // -------------------- INITIALIZATION -------------------------------
    pub fn get_or_insert_with(
        &mut self,
        parents: &[String],
        name: String,
        short: String,
        desc: String,
    ) -> RefMut<'_, View> {
        let id: Id = if parents.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", parents.join(INTERNAL_VIEW_SEP), name)
        }
        .transform(Id::new);

        self.entry(&id)
            .and_modify(|mut m| {
                m.update_or_conflict(short.clone(), desc.clone());
            })
            .or_insert_with(|| View::new(id, short, desc))
    }

    /// Builds the implicit `remote` view from `~/.commandshell/remote/manifest.toml`.
    /// The view always exists — empty while no actions are installed — so `[[include]] mod =
    /// "remote"` entries never dangle. `REMOTE_VIEW_ID` is reserved for it.
    /// All script-backed actions in `remote` are emitted to `libexec_dir`.
    pub fn insert_remote_manifest(
        &mut self,
        remote_dir: &Path,
        manifest: &RemoteManifest,
        report: &mut ScanReport,
    ) {
        let manifest_path = remote_dir.join(crate::cli::config::REMOTE_MANIFEST_FILENAME);
        let mut remote_view = View::new(
            Id::new(REMOTE_VIEW_ID.to_string()),
            String::new(),
            "Installed remote actions".to_string(),
        );
        remote_view.paths.push(remote_dir.to_path_buf());

        for (id, entry) in &manifest.actions {
            if !crate::remote::is_host_compatible_id(id) {
                continue;
            }

            if entry.is_pack() {
                for (sub_id, sub) in &entry.actions {
                    let flat_id = format!("{id}/{sub_id}");
                    let (opts, run, _visibility) = match from_opts_merged(
                        entry.opts.iter().chain(sub.opts.iter()).map(|s| s.as_str()),
                    ) {
                        Ok(parsed) => parsed,
                        Err(bad) => {
                            report.push(
                                &manifest_path,
                                "remote",
                                format!("remote action '{flat_id}' has invalid opt '{bad}'"),
                            );
                            Default::default()
                        }
                    };

                    let (path, variant) = match remote_cmd_payload(&sub.cmd, remote_dir, id) {
                        RemotePayload::Script(script_path) => {
                            (StoredPath::Bin(script_path), Variant::None)
                        }
                        RemotePayload::Cmd(cmd) => {
                            (StoredPath::Source(manifest_path.clone()), Variant::Cmd(cmd))
                        }
                        RemotePayload::MissingScript(script_path) => {
                            report.push(
                                &manifest_path,
                                "remote",
                                format!(
                                    "remote action '{flat_id}' references missing script '{}'",
                                    collapse_tilde(&script_path)
                                ),
                            );
                            (StoredPath::Source(manifest_path.clone()), Variant::Skip)
                        }
                        RemotePayload::Empty => {
                            report.push(
                                &manifest_path,
                                "remote",
                                format!("remote action '{flat_id}' has an empty 'cmd'"),
                            );
                            continue;
                        }
                    };
                    let env_conditions = sub.conditions.env_conditions();

                    let raw_tags = if sub.tags.is_empty() {
                        &entry.tags
                    } else {
                        &sub.tags
                    };
                    let mut help = sub
                        .help
                        .clone()
                        .or_else(|| entry.help.clone())
                        .unwrap_or_default();
                    help.resolve_relative(&remote_dir.join("actions").join(id));
                    let ac = Action {
                        id: ActionKey::new(flat_id),
                        path,
                        source_span: None,
                        desc: sub.desc.clone(),
                        tags: plain_tags(raw_tags),
                        tags_explicit: false,
                        remote_ref: String::new(),
                        env_conditions,
                        variant,
                        help,
                        opts,
                        run,
                        visible: true,
                    };
                    remote_view.actions.insert_overwrite(ac);
                }
                continue;
            }

            let (opts, run, _visibility) =
                match from_opts_merged(entry.opts.iter().map(|s| s.as_str())) {
                    Ok(parsed) => parsed,
                    Err(bad) => {
                        report.push(
                            &manifest_path,
                            "remote",
                            format!("remote action '{id}' has invalid opt '{bad}'"),
                        );
                        Default::default()
                    }
                };

            let (path, variant) = match remote_cmd_payload(&entry.cmd, remote_dir, id) {
                RemotePayload::Script(script_path) => (StoredPath::Bin(script_path), Variant::None),
                RemotePayload::Cmd(cmd) => {
                    (StoredPath::Source(manifest_path.clone()), Variant::Cmd(cmd))
                }
                RemotePayload::MissingScript(script_path) => {
                    report.push(
                        &manifest_path,
                        "remote",
                        format!(
                            "remote action '{id}' references missing script '{}'",
                            collapse_tilde(&script_path)
                        ),
                    );
                    (StoredPath::Source(manifest_path.clone()), Variant::Skip)
                }
                RemotePayload::Empty => {
                    report.push(
                        &manifest_path,
                        "remote",
                        format!("remote action '{id}' has an empty 'cmd'"),
                    );
                    continue;
                }
            };

            let mut help = entry.help.clone().unwrap_or_default();
            help.resolve_relative(&remote_dir.join("actions").join(id));
            let ac = Action {
                id: ActionKey::new(id.clone()),
                path,
                source_span: None,
                desc: entry.desc.clone(),
                tags: plain_tags(&entry.tags),
                tags_explicit: false,
                remote_ref: String::new(),
                env_conditions: entry.conditions.env_conditions(),
                variant,
                help,
                opts,
                run,
                visible: true,
            };
            remote_view.actions.insert_overwrite(ac);
        }

        self.insert_overwrite(remote_view);
    }

    /// Resolves local `[actions.<name>] cmd = "@<id>"` and `cmd = "@<pack>/<sub-id>"` bindings
    /// against `manifest`.
    pub fn resolve_remote_refs(
        &mut self,
        remote_dir: &Path,
        manifest: &RemoteManifest,
        report: &mut ScanReport,
    ) {
        for mut view in self.iter_mut() {
            if view.is_remote() {
                continue;
            }
            let view_path = view.paths.first().cloned().unwrap_or_default();
            for mut ac in view.actions.iter_mut() {
                if ac.remote_ref.is_empty() {
                    continue;
                }
                let target_id = ac.remote_ref.clone();

                let Some(resolved) = manifest.resolve_action(&target_id) else {
                    let msg = if manifest
                        .actions
                        .get(&target_id)
                        .is_some_and(|e| e.is_pack())
                    {
                        format!(
                            "action '{}' references remote pack '{}' directly; use '@{target_id}/<sub-action>'",
                            ac.id, target_id
                        )
                    } else {
                        format!(
                            "action '{}' references uninstalled remote action '{}'",
                            ac.id, target_id
                        )
                    };
                    report.push(&view_path, "remote", msg);
                    ac.variant = Variant::Skip;
                    continue;
                };

                if !resolved.is_host_compatible() {
                    ac.variant = Variant::Skip;
                    continue;
                }
                ac.env_conditions.extend(resolved.env_conditions());

                if matches!(ac.variant, Variant::None) {
                    match remote_cmd_payload(resolved.cmd(), remote_dir, resolved.entry_id) {
                        RemotePayload::Script(script_path) => {
                            ac.path = StoredPath::Bin(script_path);
                        }
                        RemotePayload::Cmd(cmd) => ac.variant = Variant::Cmd(cmd),
                        RemotePayload::MissingScript(script_path) => {
                            report.push(
                                &view_path,
                                "remote",
                                format!(
                                    "action '{}' references remote '{}' with missing script '{}'",
                                    ac.id,
                                    target_id,
                                    collapse_tilde(&script_path)
                                ),
                            );
                            ac.variant = Variant::Skip;
                            continue;
                        }
                        RemotePayload::Empty => {}
                    }
                }

                if ac.desc.is_empty() {
                    ac.desc = resolved.desc().to_string();
                }
                if !ac.tags_explicit {
                    ac.tags = plain_tags(resolved.raw_tags());
                }
                if matches!(ac.help, HelpSource::None)
                    && let Some(help) = resolved.help()
                {
                    let mut help = help.clone();
                    help.resolve_relative(&remote_dir.join("actions").join(resolved.entry_id));
                    ac.help = help;
                }
                if let Ok((remote_opts, remote_run, _)) = from_opts_merged(resolved.opts()) {
                    ac.opts.merge_base(&remote_opts);
                    ac.run.merge_base(&remote_run);
                }
            }
        }
    }

    // --------------------- DISPLAY ---------------------------------------
    pub fn show_list_simple(&self, style: bool, sort: bool) -> String {
        let mut out = String::new();

        let iter: Box<dyn Iterator<Item = _>> = if sort {
            let mut items: Vec<_> = self.iter().collect();
            items.sort_unstable_by(|a, b| a.id.cmp(&b.id));
            Box::new(items.into_iter())
        } else {
            Box::new(self.iter())
        };

        for m in iter {
            out.push_str(&render_name(&m.to_string(), &m.short, style));
            out.push('\n');

            // details
            let sub = m.show_list(None, style, sort);
            for line in sub.lines() {
                out.push('\t');
                out.push_str(line);
                out.push('\n');
            }
        }

        out
    }

    // ----------------------------- POST-INITALIZATION -----------------------------
    /// Retains every action matching `filter` in every view, then prunes inclusion entries
    /// pointing at a removed action.
    ///
    /// Removal is tracked by full [`ActionKey`], so a filtered-out lib action never prunes the
    /// inclusion entry of a surviving normal action of the same name. Views themselves and `"."`
    /// subview navigation entries are never filtered out. A filter with neither a positive nor a
    /// negative pattern is a no-op.
    pub fn retain_tagged(&mut self, filter: &FiltersOr) {
        if filter.is_unfiltered() {
            return;
        }

        let mut removed: HashSet<(Id, ActionKey)> = HashSet::new();
        for mut view in self.iter_mut() {
            let view_id = view.id.clone();
            let mut removed_here = Vec::new();
            view.actions.retain(|ac| {
                let keep = filter.matches_all(&ac.tags);
                if !keep {
                    removed_here.push(ac.id.clone());
                }
                keep
            });
            removed.extend(
                removed_here
                    .into_iter()
                    .map(|action| (view_id.clone(), action)),
            );
        }

        for mut view in self.iter_mut() {
            let parent_id = view.id.clone();
            for (target, incl) in view.inclusions.iter_mut() {
                let Some(target) = resolve_inclusion_target(&parent_id, target) else {
                    continue;
                };
                incl.actions.retain(|action, _| {
                    action == SELF_ACTION_KEY
                        || !removed.contains(&(target.clone(), ActionKey::new(action.clone())))
                });
            }
        }
    }

    /// 0. Inclusions are first to a view from a view-config in [`View::update_from_config`]
    /// -
    /// 1. Flat inclusions have their actions filled out with all the actions of their target.
    /// 2. Relative naming in `self` field is expanded.
    /// 4. For each view, there is just one entry for each inclusion.
    ///
    /// lowpri: this could be refactored into a method on inclusions
    /// todo: test
    pub fn compute_inclusions(&mut self, report: &mut ScanReport) {
        // parent_view, new_inclusions
        let mut new_inclusions: HashMap<Id, Inclusions> = HashMap::new();
        let mut parent_included_names = HashSet::new();

        for parent in self.iter() {
            let parent_path = parent.paths.first().cloned().unwrap_or_default();
            parent_included_names.clear();
            for (_incl_target, incl) in parent.inclusions.iter() {
                // resolve relative _incl_target to actual Id
                let incl_target = match resolve_inclusion_target(&parent.id, _incl_target) {
                    Some(target) => target,
                    None => {
                        report.push(
                            &parent_path,
                            "inclusion",
                            format!(
                                "Relative views must follow the format of either '.' or './x': {_incl_target}"
                            ),
                        );
                        continue;
                    }
                };

                if incl_target == parent.id {
                    report.push(
                        &parent_path,
                        "inclusion",
                        format!("Self-referential key found in {parent}"),
                    );
                    continue;
                }

                // look up incl_target from views
                let Some(target_view) = self.get(&incl_target) else {
                    report.push(
                        &parent_path,
                        "inclusion",
                        format!("View not found: {incl_target}"),
                    );
                    continue;
                };

                // get the (current) computed inclusions for the current view
                let curr_inclusions = new_inclusions.entry(parent.id.clone()).or_default();

                // ------------- edit current inclusion -------------
                let mut incl = incl.clone();

                // Explicitly listed action keys (excluding ".") must resolve to an invokable
                // action of the target view.
                let mut missing = false;
                let mut stale_exclusions = Vec::new();
                for (action, rename) in &incl.actions {
                    if action == SELF_ACTION_KEY {
                        continue;
                    }
                    if target_view
                        .actions
                        .get(&ActionKey::new(action.clone()))
                        .is_some_and(|ac| ac.is_invokable())
                    {
                        continue;
                    }
                    // An empty rename under `flat` is an exclusion marker: once the target
                    // action is gone it excludes nothing, so it must not fail the inclusion.
                    if incl.flat && rename.is_empty() {
                        stale_exclusions.push(action.clone());
                        continue;
                    }
                    report.push(
                        &parent_path,
                        "inclusion",
                        format!(
                            "Action '{action}' is not an invokable action of view {incl_target}"
                        ),
                    );
                    missing = true;
                }
                for action in stale_exclusions {
                    warn!(
                        "{}: dropping exclusion '{action}', not an action of {incl_target}",
                        collapse_tilde(&parent_path)
                    );
                    incl.actions.remove(&action);
                }
                if missing {
                    continue;
                }

                // flat case: include all visible actions; non-empty entries rename (and can
                // surface hidden invokable actions), empty entries exclude, and "." still
                // includes the view submenu.
                if incl.flat {
                    let mut expanded = HashMap::new();
                    if let Some(self_rename) = incl.actions.remove(SELF_ACTION_KEY) {
                        expanded.insert(SELF_ACTION_KEY.to_string(), self_rename);
                    }
                    for ac in target_view.actions.iter().filter(|ac| ac.is_invokable()) {
                        match incl.actions.get(&ac.id.1) {
                            Some(rename) if rename.is_empty() => {}
                            Some(rename) => {
                                expanded.insert(ac.id.1.clone(), rename.clone());
                            }
                            None if ac.is_visible() => {
                                expanded.insert(ac.id.1.clone(), String::new());
                            }
                            None => {}
                        }
                    }
                    incl.actions = expanded;
                    incl.flat = false;
                }

                // Warn when the inclusion cannot surface any runtime-visible action: a submenu
                // pointing at a view with none leaves an empty page, and a flat inclusion expands
                // to nothing. Explicitly listed hidden actions still work, so don't warn for those.
                let target_has_runtime_actions =
                    target_view.actions.iter().any(|ac| ac.is_visible())
                        || target_view
                            .inclusions
                            .values()
                            .any(|incl| !incl.actions.is_empty() || incl.flat);
                let has_submenu = incl.actions.contains_key(SELF_ACTION_KEY);
                let has_action_entries = incl.actions.keys().any(|k| k != SELF_ACTION_KEY);
                if !target_has_runtime_actions && (has_submenu || !has_action_entries) {
                    warn!(
                        "{}: view '{incl_target}' included in '{parent}' has no actions visible at runtime{}",
                        collapse_tilde(&parent_path),
                        if has_submenu {
                            " (its submenu will be empty)"
                        } else {
                            ""
                        }
                    );
                }

                // check included names (both view submenu "." and actions) don't conflict
                for (action, rename) in &incl.actions {
                    let name = if action == SELF_ACTION_KEY {
                        Inclusion::resolved_name(&incl_target, rename)
                    } else {
                        Inclusion::resolved_name(action, rename)
                    };
                    if parent.contains_action(name)
                        || !parent_included_names.insert(name.to_string())
                    {
                        report.push(
                            &parent_path,
                            "inclusion",
                            format!(
                                "Inclusion '{name}' conflicts with an existing action in {parent}"
                            ),
                        );
                        continue;
                    }
                }

                // insert (or merge) this inclusion pair so that
                // the there is just one inclusion pair (target, [`Inclusion`]) per target in curr_view.

                let name = incl_target.to_string();
                match curr_inclusions.entry(incl_target) {
                    Entry::Vacant(vacant) => {
                        vacant.insert(incl);
                    }
                    Entry::Occupied(mut occupied) => {
                        occupied.get_mut().merge(incl, &name, &parent_path, report);
                    }
                };
            }
        }

        for (m_id, inclusions) in new_inclusions {
            if let Some(mut m) = self.get_mut(&m_id) {
                m.inclusions = inclusions;
            }
        }
    }

    pub fn check_envs(&mut self) {
        for curr_view in self.iter() {
            for (k, v) in curr_view.envs.iter() {
                if v.is_empty() {
                    if std::env::var(k).is_ok() {
                        // nothing
                    } else {
                        warn!("env var '{}' for view '{curr_view}' is unset.", k);
                    }
                }
            }
        }
    }

    /// Use current environment to supply values for empty envs.
    pub fn check_envs_mut(&mut self) {
        for mut curr_view in self.iter_mut() {
            let curr_view_name = curr_view.id.to_string();
            for (k, v) in curr_view.envs.iter_mut() {
                if v.is_empty() {
                    if let Ok(ev) = std::env::var(k)
                        && !ev.is_empty()
                    {
                        *v = ev;
                    } else {
                        warn!("env var '{}' for view '{}' is unset.", k, curr_view_name);
                    }
                }
            }
        }
    }
}

fn plain_tags(tags: &[String]) -> Vec<String> {
    tags.iter()
        .filter(|tag| tags::is_plain_tag(tag))
        .cloned()
        .collect()
}

/// What a manifest entry provides for invoking the action.
enum RemotePayload {
    Script(PathBuf),
    Cmd(String),
    MissingScript(PathBuf),
    Empty,
}

fn remote_cmd_payload(cmd: &str, remote_dir: &Path, dir_id: &str) -> RemotePayload {
    if let Some(entry) = script_entry(cmd) {
        let script_path = remote_dir.join("actions").join(dir_id).join(entry);
        if script_path.exists() {
            RemotePayload::Script(script_path)
        } else {
            RemotePayload::MissingScript(script_path)
        }
    } else if !cmd.trim().is_empty() {
        RemotePayload::Cmd(cmd.to_string())
    } else {
        RemotePayload::Empty
    }
}

fn render_name(name: &str, alias: &str, style: bool) -> String {
    let mut out = String::new();

    out.push_str(name);

    if !alias.is_empty() {
        if style {
            // italic alias without parentheses
            out.push_str(" \x1b[3m");
            out.push_str(" (");
            out.push_str(alias);
            out.push(')');
            out.push_str("\x1b[0m");
        } else {
            // plain parentheses
            out.push_str(" (");
            out.push_str(alias);
            out.push(')');
        }
    }

    out
}

// -------------------------------------------------------------

/// Resolves an inclusion target view key the way [`Views::compute_inclusions`] does, `None`
/// for a malformed relative key.
fn resolve_inclusion_target(parent: &Id, target: &Id) -> Option<Id> {
    match target.strip_prefix('.') {
        Some(rel_view) if rel_view.starts_with('/') => Some(Id::new(format!("{parent}{rel_view}"))),
        Some(_) => None,
        None => Some(target.clone()),
    }
}

impl IdHashItem for View {
    type Key<'a> = &'a Id;

    fn key(&self) -> Self::Key<'_> {
        &self.id
    }

    id_upcast!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::actions::{Action, ActionKey};
    use crate::compile::opts::ActionOpts;
    use crate::remote::manifest::{ActionManifest, InstalledRemoteAction};
    use std::path::PathBuf;

    fn remote_action(tags: &[&str]) -> InstalledRemoteAction {
        InstalledRemoteAction {
            manifest: ActionManifest {
                id: None,
                name: None,
                desc: "remote status".into(),
                notes: String::new(),
                version: None,
                authors: Vec::new(),
                license: None,
                tags: tags.iter().map(|tag| tag.to_string()).collect(),
                cmd: "git status".into(),
                actions: Default::default(),
                opts: Vec::new(),
                help: None,
                conditions: Default::default(),
            },
            sha256: String::new(),
            source: None,
        }
    }

    fn bound(name: &str, tags_explicit: bool, tags: &[&str]) -> Action {
        Action {
            id: ActionKey::new(name.into()),
            path: StoredPath::Source(PathBuf::from("/tmp/commandshell.toml")),
            source_span: None,
            variant: Variant::None,
            desc: String::new(),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            tags_explicit,
            remote_ref: "git-status".into(),
            env_conditions: Default::default(),
            opts: ActionOpts::new(),
            run: Default::default(),
            help: HelpSource::None,
            visible: true,
        }
    }

    #[test]
    fn retain_tagged_prunes_actions_and_inclusions() {
        fn action(name: &str, tags: &[&str]) -> Action {
            Action {
                id: ActionKey::new(name.into()),
                path: StoredPath::Source(PathBuf::from("/tmp/a.zshrc")),
                source_span: None,
                variant: Variant::None,
                desc: String::new(),
                tags: tags.iter().map(|tag| tag.to_string()).collect(),
                tags_explicit: true,
                remote_ref: String::new(),
                env_conditions: Default::default(),
                opts: ActionOpts::new(),
                run: Default::default(),
                help: HelpSource::None,
                visible: true,
            }
        }

        let mut main = View::new(Id::new("main".into()), String::new(), String::new());
        main.actions.add(action("git", &["git"])).unwrap();
        main.actions.add(action("keyed", &["key:^G"])).unwrap();
        main.inclusions.insert(
            Id::new("other".into()),
            Inclusion {
                actions: std::collections::HashMap::from([
                    (".".to_string(), String::new()),
                    ("keep".to_string(), String::new()),
                    ("drop".to_string(), String::new()),
                ]),
                flat: false,
            },
        );

        let mut other = View::new(Id::new("other".into()), String::new(), String::new());
        other.actions.add(action("keep", &["git"])).unwrap();
        other.actions.add(action("drop", &["slow"])).unwrap();

        let mut views = Views::new();
        views.insert_overwrite(main);
        views.insert_overwrite(other);

        views.retain_tagged(&FiltersOr::from_patterns(&["git".to_string()]));

        let main = views.get(&Id::new("main".into())).unwrap();
        assert!(main.actions.contains_key(&ActionKey::new("git".into())));
        assert!(!main.actions.contains_key(&ActionKey::new("keyed".into())));
        let mut included: Vec<_> = main.inclusions[&Id::new("other".into())]
            .actions
            .keys()
            .cloned()
            .collect();
        included.sort();
        assert_eq!(included, [".", "keep"]);

        let other = views.get(&Id::new("other".into())).unwrap();
        assert!(other.actions.contains_key(&ActionKey::new("keep".into())));
        assert!(!other.actions.contains_key(&ActionKey::new("drop".into())));
    }

    #[test]
    fn bound_remote_actions_inherit_and_override_plain_tags() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = RemoteManifest::default();
        // postprocessor tags on a remote entry must never reach an action
        manifest
            .actions
            .insert("git-status".into(), remote_action(&["git", "key:^G"]));

        let mut views = Views::new();
        let mut view = View::new(Id::new("local".into()), String::new(), String::new());
        view.actions.add(bound("inherits", false, &[])).unwrap();
        view.actions.add(bound("cleared", true, &[])).unwrap();
        view.actions
            .add(bound("replaced", true, &["alias:gst"]))
            .unwrap();
        views.insert_overwrite(view);

        let mut report = ScanReport::default();
        views.insert_remote_manifest(dir.path(), &manifest, &mut report);
        views.resolve_remote_refs(dir.path(), &manifest, &mut report);
        assert!(report.is_empty(), "{report}");

        let remote = views.get(&Id::new("remote".into())).unwrap();
        let tags = &remote
            .actions
            .get(&ActionKey::new("git-status".into()))
            .unwrap()
            .tags;
        assert_eq!(tags, &["git"]);

        let local = views.get(&Id::new("local".into())).unwrap();
        let tags = |name: &str| {
            &local
                .actions
                .get(&ActionKey::new(name.into()))
                .unwrap()
                .tags
        };
        assert_eq!(tags("inherits"), &["git"]);
        assert!(tags("cleared").is_empty());
        assert_eq!(tags("replaced"), &["alias:gst"]);
    }

    #[test]
    fn remote_pack_materializes_subview_and_resolves_pack_refs() {
        use crate::remote::manifest::PackSubAction;
        use std::collections::BTreeMap;

        let dir = tempfile::tempdir().unwrap();
        let mut manifest = RemoteManifest::default();
        manifest.actions.insert(
            "linecast".into(),
            InstalledRemoteAction {
                manifest: ActionManifest {
                    id: None,
                    name: Some("linecast".into()),
                    desc: "Weather and sky".into(),
                    notes: String::new(),
                    version: Some("0.1.0".into()),
                    authors: Vec::new(),
                    license: None,
                    tags: vec!["weather".into()],
                    cmd: String::new(),
                    actions: BTreeMap::from([
                        (
                            "weather".into(),
                            PackSubAction {
                                name: None,
                                desc: "Forecast".into(),
                                cmd: "linecast weather".into(),
                                opts: Vec::new(),
                                tags: Vec::new(),
                                help: None,
                                conditions: Default::default(),
                            },
                        ),
                        (
                            "radar".into(),
                            PackSubAction {
                                name: None,
                                desc: "Radar".into(),
                                cmd: "linecast radar".into(),
                                opts: Vec::new(),
                                tags: vec!["maps".into()],
                                help: None,
                                conditions: Default::default(),
                            },
                        ),
                    ]),
                    opts: Vec::new(),
                    help: None,
                    conditions: Default::default(),
                },
                sha256: String::new(),
                source: None,
            },
        );

        let mut local = View::new(Id::new("main".into()), String::new(), String::new());
        let mut weather_ref = bound("w", false, &[]);
        weather_ref.remote_ref = "linecast/weather".into();
        local.actions.add(weather_ref).unwrap();

        let mut views = Views::new();
        views.insert_overwrite(local);
        let mut report = ScanReport::default();
        views.insert_remote_manifest(dir.path(), &manifest, &mut report);
        views.resolve_remote_refs(dir.path(), &manifest, &mut report);

        let remote = views.get(&Id::new("remote".into())).unwrap();
        assert!(views.get(&Id::new("remote/linecast".into())).is_none());
        assert_eq!(remote.actions.len(), 2);
        assert_eq!(
            remote
                .actions
                .get(&ActionKey::new("linecast/weather".into()))
                .unwrap()
                .tags,
            vec!["weather".to_string()]
        );
        assert_eq!(
            remote
                .actions
                .get(&ActionKey::new("linecast/radar".into()))
                .unwrap()
                .tags,
            vec!["maps".to_string()]
        );

        let main = views.get(&Id::new("main".into())).unwrap();
        let w = main.actions.get(&ActionKey::new("w".into())).unwrap();
        assert_eq!(w.desc, "Forecast");
        assert_eq!(w.tags, vec!["weather".to_string()]);
        assert!(matches!(&w.variant, Variant::Cmd(c) if c == "linecast weather"));
    }

    #[test]
    fn load_cache_migrates_legacy_help_none_by_schema_version() {
        let views_with_cmd_none = || {
            let mut views = Views::new();
            let mut view = View::new(Id::new("main".into()), String::new(), String::new());
            let mut action = bound("legacy-help", false, &[]);
            action.help = HelpSource::Command("none".into());
            view.actions.add(action).unwrap();
            views.insert_overwrite(view);
            views
        };

        for (schema_version, expected) in [
            (0, HelpSource::None),
            (
                VIEWS_CACHE_SCHEMA_VERSION,
                HelpSource::Command("none".into()),
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("views.toml");
            let cached = TomlViews {
                schema_version,
                views: views_with_cmd_none(),
            };
            std::fs::write(&path, toml::to_string(&cached).unwrap()).unwrap();
            let loaded = Views::load_cache(&path).unwrap();
            let help = &loaded
                .get(&Id::new("main".into()))
                .unwrap()
                .actions
                .get(&ActionKey::new("legacy-help".into()))
                .unwrap()
                .help;
            assert_eq!(help, &expected, "schema_version {schema_version}");
        }
    }
}
