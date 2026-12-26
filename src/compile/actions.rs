use std::fmt;
use std::path::{Path, PathBuf};

use cba::bath::collapse_tilde;
use cba::{define_collection_wrapper, nbog};
use iddqd::{IdHashItem, IdHashMap, id_upcast};
use serde::{Deserialize, Serialize};

use super::config::ConfigAction;
use super::opts::{ActionOpts, RunOpts, from_opts_merged};
use crate::cli::config::PostprocessorMap;
use crate::conditions::EnvConditions;
use crate::errors::{AddActionError, is_allowed};
use crate::shell::{Dialect, source_target};
use crate::tags;
use crate::{errors::ConfigError, preview::HelpSource};

// -------------------------------------- ACTIONKEY --------------------------------------------------------

#[derive(
    PartialEq, Eq, Hash, Clone, Copy, Debug, Default, Serialize, Deserialize, PartialOrd, Ord,
)]
pub enum ActionType {
    #[default]
    Normal,
    Lib,
}
/// See also: [`crate::render`]

#[derive(Debug, PartialEq, Eq, Hash, Clone, Ord, PartialOrd)]
pub struct ActionKey(pub ActionType, pub String);

impl ActionKey {
    pub fn new(name: String) -> Self {
        ActionKey(ActionType::Normal, name)
    }

    pub fn new_lib(name: String) -> Self {
        ActionKey(ActionType::Lib, name)
    }

    pub fn new_auto(name: &str, enforce_lib: bool) -> Self {
        if let Some(name) = name.strip_prefix('_') {
            ActionKey::new_lib(name.to_string())
        } else if enforce_lib {
            ActionKey::new_lib(name.to_string())
        } else {
            ActionKey::new(name.to_string())
        }
    }

    pub fn lib(&self) -> bool {
        matches!(self.0, ActionType::Lib)
    }
    // possible for some method to get as ref which only need str for use in lookup?
}

// ------------------- ACTION ---------------------------------

#[derive(Serialize, Deserialize, Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct Action {
    pub id: ActionKey,

    /// path to executable or path to source file
    pub path: StoredPath,

    /// 1-based inclusive line range of the defining function in `path`, when scanned from source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_span: Option<(usize, usize)>,

    pub variant: Variant,

    /// Empty strings are null-values.
    ///
    /// # Notes
    /// This field is always empty for Variant::Alias.
    pub desc: String,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,

    /// Whether `tags` were set explicitly (in `commandshell.toml` or a source attribute) rather
    /// than inherited from a bound remote action.
    #[serde(default)]
    pub tags_explicit: bool,

    /// Remote action ID bound via `cmd = "@<id>"` in a local `commandshell.toml`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remote_ref: String,

    /// Env predicates checked when building run views.
    #[serde(default, skip_serializing_if = "EnvConditions::is_empty")]
    pub env_conditions: EnvConditions,

    pub opts: ActionOpts,
    pub run: RunOpts,

    #[serde(default)]
    pub visible: bool,

    #[serde(default, skip_serializing_if = "HelpSource::is_none")]
    pub help: HelpSource,
}

impl Action {
    pub fn new(
        key: ActionKey,
        path: StoredPath,
        desc: String,
        opts: ActionOpts,
        run: RunOpts,
    ) -> Self {
        Self {
            id: key,
            path,
            source_span: None,
            desc,
            tags: Vec::new(),
            tags_explicit: false,
            remote_ref: String::new(),
            env_conditions: EnvConditions::default(),
            variant: Variant::None,
            help: HelpSource::default(),
            opts,
            run,
            visible: false,
        }
    }

    /// Whether this action's postprocessor addenda belong in `dialect`'s source artifact.
    ///
    /// Source files route to the artifacts of their own dialect; everything else (bins and
    /// `commandshell.toml` commands) is dialect-agnostic.
    pub fn addendum_in(&self, dialect: Dialect) -> bool {
        source_target(self.path.as_path()).is_none_or(|target| target.includes(dialect))
    }

    /// Builds a standalone action from a `commandshell.toml` `[actions.<key>]` entry.
    pub fn from_config_action(
        key: ActionKey,
        ca: ConfigAction,
        path: &Path,
        procs: &PostprocessorMap,
        default_visible: bool,
    ) -> (Self, Option<ConfigError>) {
        let ConfigAction {
            desc,
            cmd,
            mut help,
            opts,
            tags,
        } = ca;

        let base_dir = path.parent().unwrap_or(Path::new(""));
        help.resolve_relative(base_dir);

        let mut err = None;
        let (tags, tags_explicit) = match tags {
            Some(raw) => match canonicalize_tags(raw, procs) {
                Ok(tags) => (tags, true),
                Err(e) => {
                    err = Some(ConfigError::InvalidTag(e));
                    (Vec::new(), true)
                }
            },
            None => (Vec::new(), false),
        };

        let (remote_ref, variant) = split_remote_cmd(cmd);

        let (opts, run, visible) = if !opts.is_empty() {
            match from_opts_merged(opts.iter().map(|s| s.as_str())) {
                Ok((opts, run, visibility)) => (opts, run, visibility.resolve(default_visible)),
                Err(bad) => {
                    err = err.or(Some(ConfigError::InvalidOpt(bad)));
                    (ActionOpts::new(), RunOpts::new(), default_visible)
                }
            }
        } else {
            (ActionOpts::new(), RunOpts::new(), default_visible)
        };

        let action = Action {
            id: key,
            path: StoredPath::Source(path.into()),
            source_span: None,
            desc,
            tags,
            tags_explicit,
            remote_ref,
            env_conditions: EnvConditions::default(),
            variant,
            help,
            opts,
            run,
            visible,
        };
        (action, err)
    }

    pub fn is_invokable(&self) -> bool {
        self.id.0 == ActionType::Normal && !self.variant.is_skip()
    }

    pub fn is_visible(&self) -> bool {
        self.is_invokable() && self.visible
    }
}

impl IdHashItem for Action {
    type Key<'a> = &'a ActionKey;

    fn key(&self) -> Self::Key<'_> {
        &self.id
    }

    id_upcast!();
}

/// `@<id>` binds a remote action (leaving no inline command); anything else is
/// an inline command.
fn split_remote_cmd(cmd: String) -> (String, Variant) {
    match cmd.strip_prefix('@') {
        Some(remote_id) => (remote_id.to_string(), Variant::None),
        None => (String::new(), Variant::Cmd(cmd)),
    }
}

/// Canonicalizes `commandshell.toml` tags (`a:gs` -> `alias:gs`) and rejects reserved syntax.
fn canonicalize_tags(tags: Vec<String>, procs: &PostprocessorMap) -> Result<Vec<String>, String> {
    tags.iter()
        .map(|tag| tags::parse_and_canonicalize(tag.trim(), procs))
        .collect()
}

// ------------------------------------------------------------------------------------------------------------

// todo: lowpri: https://stackoverflow.com/questions/78413152/serialize-toml-arrayoftables-using-inlinetables
#[derive(Debug, Serialize, Deserialize, Eq, Clone, PartialEq)]
pub enum StoredPath {
    Bin(PathBuf),
    Source(PathBuf),
}

impl StoredPath {
    pub fn as_path(&self) -> &Path {
        match self {
            StoredPath::Bin(p) | StoredPath::Source(p) => p,
        }
    }
}

impl fmt::Display for StoredPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", collapse_tilde(self.as_path()))
    }
}

pub type Keybinds = Vec<String>;

// todo: why is skip here?
#[derive(Debug, Default, PartialEq, Eq, Clone, Serialize, Deserialize, strum_macros::Display)]
#[strum(serialize_all = "lowercase")]
pub enum Variant {
    Cmd(String),
    Alias(String),
    Skip,
    #[default]
    None,
}

impl Variant {
    pub fn is_none(&self) -> bool {
        matches!(self, Variant::None)
    }

    pub fn is_skip(&self) -> bool {
        matches!(self, Variant::Skip)
    }
}

// ---------------------- ACTIONS

define_collection_wrapper!(
    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    Actions: IdHashMap<Action>
);

impl Clone for Actions {
    fn clone(&self) -> Self {
        Self::new_from(self.inner.iter().cloned().collect())
    }
}

impl Default for Actions {
    fn default() -> Self {
        Self::new()
    }
}

impl Actions {
    /// Validate and insert `action`, rejecting duplicates.
    pub fn add(&mut self, action: Action) -> Result<(), AddActionError> {
        self.add_with_override(action, false)
    }

    /// Validate and insert `action`; when `allow_overrides` is true, a later non-skip
    /// declaration replaces an earlier one and logs a note instead of returning an error.
    pub fn add_with_override(
        &mut self,
        action: Action,
        allow_overrides: bool,
    ) -> Result<(), AddActionError> {
        let key = action.id.clone();
        if !action.desc.chars().all(is_allowed::desc_char) {
            return Err(AddActionError::InvalidDesc(key.1, action.desc));
        }

        let new_path = action.path.to_string();
        let is_skip = action.variant.is_skip();
        if let Some(prev) = self.insert_overwrite(action)
            && !prev.variant.is_skip()
        {
            if is_skip {
                self.insert_overwrite(prev);
                return Ok(());
            }
            if allow_overrides {
                nbog!("Override"; "action '{}' ({} -> {})", key, prev.path, new_path);
            } else {
                return Err(AddActionError::DuplicateAction(key.1));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toml;

    #[test]
    fn actions_serde_roundtrip() {
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            actions: Actions,
        }
        let mut wrapper = Wrapper {
            actions: Actions::new(),
        };

        let acs = [
            Action {
                id: ActionKey::new("a1".into()),
                path: StoredPath::Bin("path/to/a1".into()),
                source_span: None,
                desc: "desc1".into(),
                tags: vec!["alias:a1".into(), "git".into()],
                tags_explicit: true,
                remote_ref: String::new(),
                env_conditions: EnvConditions(vec![crate::conditions::EnvCondition::NotEquals {
                    key: "NO_SLEEP".into(),
                    value: "true".into(),
                }]),
                variant: Variant::None,
                help: HelpSource::None,
                opts: ActionOpts::default(),
                run: RunOpts::default(),
                visible: true,
            },
            Action {
                id: ActionKey::new("a2".into()),
                path: StoredPath::Source("path/to/a2".into()),
                source_span: None,
                desc: "desc2".into(),
                tags: Vec::new(),
                tags_explicit: false,
                remote_ref: String::new(),
                env_conditions: EnvConditions::default(),
                variant: Variant::None,
                help: HelpSource::None,
                opts: ActionOpts::default(),
                run: RunOpts::default(),
                visible: false,
            },
        ];

        for a in acs.iter().cloned() {
            wrapper.actions.add(a).unwrap();
        }

        // serialize
        let serialized = toml::to_string(&wrapper).expect("serialization failed");
        assert!(!serialized.contains("help"));

        // deserialize
        let deserialized: Wrapper = toml::from_str(&serialized).expect("deserialization failed");

        for ac in &deserialized.actions {
            assert!(acs.contains(ac))
        }

        let mut cmd_none = acs[0].clone();
        cmd_none.id = ActionKey::new("cmd-none".into());
        cmd_none.help = HelpSource::Command("none".into());
        let serialized = toml::to_string(&cmd_none).expect("serialization failed");
        assert!(serialized.contains("help = \"none\""));
        let loaded: Action = toml::from_str(&serialized).expect("deserialization failed");
        assert_eq!(loaded.help, HelpSource::Command("none".into()));
    }
}
