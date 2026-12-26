use cba::define_collection_wrapper;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::str::FromStr;
use strum_macros::{Display, EnumString, VariantNames};

/// Whether `flag` matches any of `tokens`, case insensitively.
fn has_tok(tokens: &[&str], flag: &str) -> bool {
    tokens.iter().any(|t| t.eq_ignore_ascii_case(flag))
}

/// How an action is run once its command is resolved.
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
pub enum ExecMode {
    #[default]
    Normal,

    /// Keep the action alive in the launcher
    KeepAlive,

    /// Run in background
    Background,
}

impl ExecMode {
    fn from_flag(flag: &str) -> Option<Self> {
        if has_tok(&["ka", "keep-alive"], flag) {
            Some(Self::KeepAlive)
        } else if has_tok(&["bg", "copy"], flag) {
            Some(Self::Background)
        } else {
            None
        }
    }

    fn long_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Normal => return None,
            Self::KeepAlive => "keep-alive",
            Self::Background => "bg",
        })
    }
}

/// How an action is fed and run in the launcher.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunOpts {
    /// `>` / `prompt` / `ii`: collect arguments in the picker's input bar.
    #[serde(default)]
    pub prompt: bool,
    /// `ka`, `bg`, `copy`.
    #[serde(default)]
    pub exec_mode: ExecMode,
}

impl RunOpts {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn should_keepalive(&self) -> bool {
        self.exec_mode == ExecMode::KeepAlive
    }

    pub fn is_background(&self) -> bool {
        self.exec_mode == ExecMode::Background
    }

    /// Fill in every field still at its default value from `base`.
    pub fn merge_base(&mut self, base: &RunOpts) {
        if !self.prompt {
            self.prompt = base.prompt;
        }
        if self.exec_mode == ExecMode::default() {
            self.exec_mode = base.exec_mode;
        }
    }

    /// Parse a run flag into the field it belongs to.
    ///
    /// Returns `Ok(false)` when `flag` matches no field and `Err(flag)` when the
    /// flag is one of the removed shell-mode axes or when the flag contradicts
    /// the mode already set.
    pub fn apply_flag(&mut self, flag: &str) -> Result<bool, String> {
        // axes that fed the shell-mode line buffer and zle widgets
        if has_tok(&["-", "ib", "buffer-in"], flag)
            || has_tok(&["+", "ob", "buffer-out"], flag)
            || has_tok(&["w", "widget"], flag)
        {
            return Err(flag.into());
        }

        let mut next = *self;

        if has_tok(&[">", "prompt", "ii"], flag) {
            next.prompt = true;
        } else if let Some(mode) = ExecMode::from_flag(flag) {
            set_axis(&mut next.exec_mode, mode, ExecMode::default(), flag)?;
        } else {
            return Ok(false);
        }

        *self = next;
        Ok(true)
    }

    pub fn join_names_long(&self) -> String {
        [self.prompt.then_some("prompt"), self.exec_mode.long_name()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Set `slot` to `value`, unless it already holds a different non-default value.
fn set_axis<T: Copy + PartialEq>(
    slot: &mut T,
    value: T,
    default: T,
    flag: &str,
) -> Result<(), String> {
    if *slot == default || *slot == value {
        *slot = value;
        Ok(())
    } else {
        Err(flag.into())
    }
}

/// Parse-time tri-state visibility before resolving against a folder's default.
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Visibility {
    #[default]
    Inherit,
    Visible,
    Hidden,
}

impl Visibility {
    pub fn from_bool(visible: bool) -> Self {
        if visible { Self::Visible } else { Self::Hidden }
    }

    pub fn resolve(self, default: bool) -> bool {
        match self {
            Self::Inherit => default,
            Self::Visible => true,
            Self::Hidden => false,
        }
    }

    pub fn apply_flag(&mut self, flag: &str) -> Result<bool, String> {
        let mut next = *self;

        if has_tok(&["v", "visible"], flag) {
            set_axis(&mut next, Self::Visible, Self::Inherit, flag)?;
        } else if has_tok(&["h", "hidden"], flag) {
            set_axis(&mut next, Self::Hidden, Self::Inherit, flag)?;
        } else {
            return Ok(false);
        }

        *self = next;
        Ok(true)
    }

    /// Fill in `self` from `base` when unspecified.
    pub fn merge_base(&mut self, base: Visibility) {
        if *self == Visibility::Inherit {
            *self = base;
        }
    }
}

#[derive(
    EnumString, Display, VariantNames, Debug, Serialize, Deserialize, PartialEq, Clone, Eq, Hash,
)]
#[strum(ascii_case_insensitive)]
pub enum ActionOpt {
    /// NoNamespace
    #[strum(serialize = "nn", serialize = "no-namespace")]
    #[serde(alias = "no-namespace")]
    NN,
    /// Rewrite variables in this file
    #[strum(serialize = "rw", serialize = "rewrite")]
    #[serde(alias = "rewrite")]
    RW,
}

pub fn from_opts_merged<'a>(
    flags: impl IntoIterator<Item = &'a str>,
) -> Result<(ActionOpts, RunOpts, Visibility), String> {
    let mut run = RunOpts::new();
    let mut actions = ActionOpts::new();
    let mut visibility = Visibility::default();

    for flag in flags {
        if flag.is_empty() {
            continue;
        }
        if let Ok(a) = ActionOpt::from_str(flag) {
            actions.insert(a);
        } else if !run.apply_flag(flag)? && !visibility.apply_flag(flag)? {
            return Err(flag.into());
        }
    }

    Ok((actions, run, visibility))
}

// ----

define_collection_wrapper!(
    #[derive(Debug, PartialEq, Eq, Clone, serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    ActionOpts: HashSet<ActionOpt>
);

impl Default for ActionOpts {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionOpts {
    /// Merge inherited `base` options by unioning them into `self`.
    pub fn merge_base(&mut self, base: &Self) {
        for opt in base.iter() {
            self.insert(opt.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_opts_merged_parses_actions_and_run_fields() {
        // mix of action opts, orthogonal run flags (with aliases), and empty
        let flags = ["v", "prompt", "bg", "", "rw"];

        let (actions, run, visibility) =
            from_opts_merged(flags.iter().copied()).expect("expected flags to parse");

        let expected_actions: ActionOpts = [ActionOpt::RW].into_iter().collect();
        assert_eq!(actions, expected_actions);
        assert_eq!(visibility, Visibility::Visible);

        assert!(run.prompt);
        assert_eq!(run.exec_mode, ExecMode::Background);
        assert_eq!(run.join_names_long(), "prompt, bg");
    }

    #[test]
    fn from_opts_merged_rejects_conflicting_flags() {
        // same field, two different modes
        assert_eq!(
            from_opts_merged(["bg", "keep-alive"]).unwrap_err(),
            "keep-alive"
        );
        assert_eq!(from_opts_merged(["v", "h"]).unwrap_err(), "h");

        // repeating a flag on the same field is not a conflict
        assert!(from_opts_merged(["prompt", ">", "ii"]).is_ok());
        assert!(from_opts_merged(["KA", "keep-alive"]).is_ok());
        assert!(from_opts_merged(["visible", "v"]).is_ok());

        assert_eq!(from_opts_merged(["NN", "NOPE"]).unwrap_err(), "NOPE");
    }

    #[test]
    fn from_opts_merged_rejects_removed_shell_axes() {
        for flag in [
            "-",
            "ib",
            "buffer-in",
            "+",
            "ob",
            "buffer-out",
            "w",
            "widget",
        ] {
            assert_eq!(from_opts_merged([flag]).unwrap_err(), flag);
        }
    }

    #[test]
    fn run_opts_merge_base_fills_defaults() {
        let mut run = RunOpts {
            exec_mode: ExecMode::Background,
            ..Default::default()
        };
        run.merge_base(&RunOpts {
            prompt: true,
            exec_mode: ExecMode::KeepAlive,
        });

        assert!(run.prompt);
        assert_eq!(run.exec_mode, ExecMode::Background);
    }

    #[test]
    fn deserialize_action_and_run_opts_from_toml() {
        #[derive(Deserialize, Serialize)]
        struct TestConfig {
            actions: ActionOpts,
            run: RunOpts,
        }

        let toml_str = r#"
            actions = ["rewrite", "NN"]

            [run]
            prompt = true
            exec_mode = "Background"
        "#;

        let cfg: TestConfig =
            toml::from_str(toml_str).expect("toml deserialization should succeed");

        let expected_actions: ActionOpts = [ActionOpt::NN, ActionOpt::RW].into_iter().collect();
        assert_eq!(cfg.actions, expected_actions);

        assert!(cfg.run.prompt);
        assert_eq!(cfg.run.exec_mode, ExecMode::Background);

        let serialized = toml::to_string(&cfg).expect("serialization should succeed");
        assert!(serialized.contains("Background"), "{serialized}");
    }
}
