use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
};

use cba::define_collection_wrapper;
use iddqd::IdHashMap;

use crate::{
    cli::config::{REMOTE_VIEW_ID, cfg},
    compile::{
        actions::*,
        opts::{ActionOpt, ActionOpts, RunOpts},
        views::View,
    },
    conditions::EnvConditions,
    errors::is_allowed::VIEW_SEP,
    preview::HelpSource,
    run::globals::GLOBAL,
    shell::Dialect,
};

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Cmd {
    pub variant: Variant,
    pub help: HelpSource,
    pub run: RunOpts,
    pub opts: ActionOpts,
    pub tags: Vec<String>,
    pub source: StoredPath,
    pub remote_ref: String,
    pub env_conditions: EnvConditions,
    pub source_span: Option<(usize, usize)>,
}

impl Cmd {
    /// Whether this action suppresses its view namespace prefix.
    pub fn nn(&self) -> bool {
        self.opts.contains(&ActionOpt::NN)
    }

    /// The resolved shell/binary name for this action, honoring `ActionOpt::NN`.
    pub fn bin_name(&self, name: &str, view: &RunView) -> String {
        if self.nn() {
            name.to_string()
        } else {
            view.canonicalize(name)
        }
    }

    /// Path a [`StoredPath::Bin`] action is invoked through.
    ///
    /// Binaries are normally symlinked into the link dir (or `libexec_dir` for
    /// the remote view), but an action can be invoked before links are
    /// generated, so fall back to the scanned path.
    pub fn bin_path(&self, name: &str, view: &RunView) -> Cow<'_, Path> {
        let base_dir = if view.id == REMOTE_VIEW_ID {
            cfg().libexec_dir()
        } else {
            cfg().link_dir()
        };
        let link_path = base_dir.join(self.bin_name(name, view));

        match &self.source {
            StoredPath::Bin(orig_path) if !link_path.exists() => Cow::Borrowed(orig_path.as_path()),
            _ => Cow::Owned(link_path),
        }
    }

    /// The command string this action resolves to for display, usage, and
    /// prompt substitution.
    pub fn cmd_path(&self, name: &str, view: &RunView) -> String {
        if matches!(self.source, StoredPath::Bin(_)) {
            return self.bin_path(name, view).display().to_string();
        }
        match &self.variant {
            Variant::Alias(x) | Variant::Cmd(x) => x.clone(),
            Variant::None => self.bin_name(name, view),
            Variant::Skip => String::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Link {
    pub target_view: String,
    pub target_action: String,
}

#[derive(Debug, Clone)]
pub enum RunKind {
    // lookup view/action
    View { target: String },
    Link(Link), // we don't want to fully resolve at initialization because of the data shape is different
    Cmd(Cmd),   // "base" item

    AllCmd { parent: String, cmd: Cmd },
    AllView { num_actions: usize },
    Special(String),
}

#[derive(Debug, Clone)]
pub struct RunItem {
    pub name: String,
    pub alias: String,
    pub desc: String,
    pub kind: RunKind,
    pub visible: bool,
    /// User-hidden at runtime via `aliases.toml` (`hide = true`), independent
    /// of compile-time visibility and `--tags`.
    pub hidden: bool,
}

impl RunItem {
    /// See [`RunView::new`]
    pub fn new_cmd(a: Action) -> Self {
        let visible = a.is_visible();
        RunItem {
            name: a.id.1,
            alias: String::new(), // assigned later in [`assign_aliases`]
            desc: a.desc,
            visible,
            hidden: false,
            kind: RunKind::Cmd(Cmd {
                variant: a.variant,
                help: a.help,
                run: a.run,
                opts: a.opts,
                tags: a.tags,
                source: a.path,
                remote_ref: a.remote_ref,
                env_conditions: a.env_conditions,
                source_span: a.source_span,
            }),
        }
    }

    pub fn new_all_view(m: &RunView) -> Self {
        RunItem {
            name: m.id.clone(),
            alias: m.short.clone(),
            desc: m.desc.clone(),
            visible: true,
            hidden: false,
            kind: RunKind::AllView {
                num_actions: m.displayed_actions().count(),
            },
        }
    }

    // todo: customizable help for views
    pub fn new_view(name: String, desc: String, target: String) -> Self {
        RunItem {
            name,
            alias: String::new(), // this is populated later
            desc,
            visible: true,
            hidden: false,
            kind: RunKind::View { target },
        }
    }

    pub fn new_link(
        name: String,
        desc: String,
        target_view: String,
        target_action: String,
    ) -> Self {
        RunItem {
            name,
            alias: String::new(),
            desc,
            visible: true,
            hidden: false,
            kind: RunKind::Link(Link {
                target_view,
                target_action,
            }),
        }
    }

    pub fn get_view(&self) -> Option<&String> {
        match &self.kind {
            RunKind::AllCmd { parent, .. } => Some(parent),
            RunKind::AllView { .. } => Some(&self.name),
            _ => None,
        }
    }
}

define_collection_wrapper!(#[derive(Debug, Clone)] RunActions: IdHashMap<RunItem>);

// -------------------- Conversion from compile types -------------------------------------
#[derive(Debug, Clone)] // feels like we don't need clone but not sure how to juggle the lifetimes
pub struct RunView {
    pub id: String, // name field is here as well as on the key for convenience
    pub actions: RunActions,
    pub short: String,
    pub desc: String,
    pub paths: Vec<PathBuf>,
    pub envs: HashMap<String, String>,
    pub ab: String,
    /// Whether aliases are generated for unpinned actions (see [`assign_aliases`]).
    pub auto_alias: bool,
}

impl RunView {
    pub(crate) fn new(
        View {
            id,
            short,
            desc,
            paths,
            envs,
            actions,
            ab,
            settings,
            ..
        }: View,
    ) -> Self {
        let actions = actions
            .into_iter()
            .filter(|ac| ac.is_invokable() && ac.env_conditions.satisfied())
            .map(RunItem::new_cmd)
            .collect();

        Self {
            id: id.to_string(),
            actions,
            short,
            desc,
            paths,
            envs,
            ab,
            auto_alias: settings.auto_alias,
        }
    }

    pub fn displayed_actions(&self) -> impl Iterator<Item = &RunItem> {
        self.actions
            .iter()
            .filter(|item| item.visible && (!item.hidden || GLOBAL::show_hidden()))
    }

    pub fn canonicalize(&self, action_name: &str) -> String {
        let view = if !self.short.is_empty() {
            &self.short
        } else {
            &self.id.replace('/', VIEW_SEP)
        };

        let action = action_name.replace('/', VIEW_SEP);
        format!("{view}{VIEW_SEP}{action}")
    }
}

// ----------------------- Alias mapping --------------------
/// View id -> short-name alias, used when expanding `RunKind::View` inclusions.
pub type AliasMap = HashMap<String, String>;

// Representation of views for run (selection + invocation) ----
define_collection_wrapper!(RunViews: IdHashMap<RunView>);

impl RunViews {
    /// Every action of every local view, flattened for the `AllActions` pane.
    ///
    /// The implicit `remote` view is excluded: its actions are only reachable
    /// when a local view binds them via `cmd = "@<id>"`.
    pub fn all_actions(&self) -> impl Iterator<Item = RunItem> {
        self.iter()
            .filter(|m| m.id != crate::cli::config::REMOTE_VIEW_ID)
            .flat_map(|m| {
                m.displayed_actions().cloned().filter_map(
                    |RunItem {
                         name,
                         alias,
                         desc,
                         visible,
                         hidden,
                         kind,
                     }| {
                        if let RunKind::Cmd(inner) = kind {
                            let ret = RunItem {
                                name,
                                alias,
                                desc,
                                visible,
                                hidden,
                                kind: RunKind::AllCmd {
                                    parent: m.id.clone(),
                                    cmd: inner,
                                },
                            };
                            Some(ret)
                        } else {
                            None
                        }
                    },
                )
            })
    }

    pub fn all_views(&self) -> impl Iterator<Item = RunItem> {
        self.iter()
            .filter(|m| {
                m.id != crate::cli::config::REMOTE_VIEW_ID
                    && (m.id == "main" || m.displayed_actions().next().is_some())
            })
            .map(RunItem::new_all_view)
    }

    /// Actions whose execution depends on generated/linked artifacts that do not exist yet.
    pub fn unapplied_actions(&self, dialect: Option<Dialect>) -> Vec<String> {
        let mut source_missing = None;
        let link_dir = cfg().link_dir();
        let libexec_dir = cfg().libexec_dir();
        let mut names = Vec::new();
        for view in self.iter() {
            let base_dir = if view.id == REMOTE_VIEW_ID {
                &libexec_dir
            } else {
                &link_dir
            };
            for item in view.actions.iter() {
                let RunKind::Cmd(cmd) = &item.kind else {
                    continue;
                };
                let missing = match &cmd.source {
                    StoredPath::Bin(_) if cmd.opts.contains(&ActionOpt::RW) => {
                        !base_dir.join(cmd.bin_name(&item.name, view)).exists()
                    }
                    StoredPath::Source(_) if matches!(cmd.variant, Variant::None) => {
                        dialect.is_some_and(|dialect| {
                            *source_missing
                                .get_or_insert_with(|| !cfg().generated_source(dialect).is_file())
                        })
                    }
                    _ => false,
                };
                if missing {
                    names.push(cmd.bin_name(&item.name, view));
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }
}

// -----------------------------------------------------

impl std::ops::Deref for RunItem {
    type Target = RunKind;
    fn deref(&self) -> &Self::Target {
        &self.kind
    }
}

impl std::ops::DerefMut for RunItem {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.kind
    }
}

impl iddqd::IdHashItem for RunItem {
    type Key<'a> = &'a String;

    fn key(&self) -> Self::Key<'_> {
        &self.name
    }

    iddqd::id_upcast!();
}

impl iddqd::IdHashItem for RunView {
    type Key<'a> = &'a String;

    fn key(&self) -> Self::Key<'_> {
        &self.id
    }

    iddqd::id_upcast!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::{
        Id,
        actions::{Action, ActionKey},
        views::Views,
    };
    use crate::preview::HelpSource;

    fn action(name: &str) -> Action {
        Action {
            id: ActionKey::new(name.into()),
            path: StoredPath::Source(PathBuf::from("/tmp/a.zshrc")),
            source_span: None,
            variant: Variant::None,
            desc: String::new(),
            tags: Vec::new(),
            tags_explicit: false,
            remote_ref: String::new(),
            env_conditions: EnvConditions::default(),
            opts: Default::default(),
            run: Default::default(),
            help: HelpSource::None,
            visible: true,
        }
    }

    fn run_view(id: &str, items: Vec<RunItem>) -> RunView {
        let mut actions = RunActions::new();
        for item in items {
            actions.inner.insert_overwrite(item);
        }
        RunView {
            id: id.to_string(),
            actions,
            short: String::new(),
            desc: String::new(),
            paths: Vec::new(),
            envs: HashMap::new(),
            ab: String::new(),
            auto_alias: false,
        }
    }

    #[test]
    fn failing_env_conditions_are_omitted_from_run_view() {
        let mut view = View::new(Id::new("v".into()), String::new(), String::new());
        let mut failing = action("failing");
        failing.env_conditions = EnvConditions(vec![crate::conditions::EnvCondition::Equals {
            key: "COMMANDSHELL_ENV_CONDITION_TEST_UNSET".into(),
            value: "1".into(),
        }]);
        view.actions.add(failing).unwrap();
        let mut passing = action("passing");
        passing.env_conditions = EnvConditions(vec![crate::conditions::EnvCondition::Equals {
            key: "COMMANDSHELL_ENV_CONDITION_TEST_UNSET".into(),
            value: String::new(),
        }]);
        view.actions.add(passing).unwrap();

        let run = RunView::new(view);
        assert!(run.actions.get(&"failing".to_string()).is_none());
        assert!(run.actions.get(&"passing".to_string()).is_some());
    }

    #[test]
    fn all_views_omits_empty_non_main_views_and_remote() {
        let mut views = RunViews::new();
        views.inner.insert_overwrite(run_view("empty", Vec::new()));
        views.inner.insert_overwrite(run_view(
            "links",
            vec![RunItem::new_view(
                "sub".into(),
                String::new(),
                "target".into(),
            )],
        ));
        views
            .inner
            .insert_overwrite(run_view("cmd", vec![RunItem::new_cmd(action("status"))]));
        views.inner.insert_overwrite(run_view("main", Vec::new()));
        views.inner.insert_overwrite(run_view(
            crate::cli::config::REMOTE_VIEW_ID,
            vec![RunItem::new_cmd(action("remote"))],
        ));

        let mut names: Vec<_> = views.all_views().map(|item| item.name).collect();
        names.sort();
        assert_eq!(names, ["cmd", "links", "main"]);
    }

    #[test]
    fn all_actions_excludes_the_implicit_remote_view() {
        let mut views = Views::new();
        for id in ["local", crate::cli::config::REMOTE_VIEW_ID] {
            let mut view = View::new(Id::new(id.into()), String::new(), String::new());
            view.actions.add(action("status")).unwrap();
            views.insert_overwrite(view);
        }

        let run_views = RunViews::from(views);
        let parents: Vec<_> = run_views
            .all_actions()
            .map(|item| item.get_view().cloned())
            .collect();

        assert_eq!(parents, [Some("local".to_string())]);
    }
}
