use std::convert::TryFrom;

use cba::bath::collapse_tilde;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::shell::{ShellFlavor, resolved_flavor};
use crate::system::HOST_INFO;

/// Static OS tokens allowed in the first host-prefix position of an action/pack ID.
pub const OS_TOKENS: &[&str] = &["linux", "macos", "windows", "unix"];

/// Host applicability parsed from an action/pack ID prefix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostScope {
    pub os: Option<String>,
    pub arch: Option<String>,
    pub distro: Option<String>,
}

impl HostScope {
    pub fn matches_current(&self) -> bool {
        if let Some(os) = &self.os {
            let matches = if os == "unix" {
                HOST_INFO.os != "windows"
            } else {
                HOST_INFO.os.eq_ignore_ascii_case(os)
            };
            if !matches {
                return false;
            }
        }
        if let Some(arch) = &self.arch
            && !HOST_INFO.arch.eq_ignore_ascii_case(arch)
        {
            return false;
        }
        if let Some(distro) = &self.distro
            && !HOST_INFO
                .distro
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case(distro))
        {
            return false;
        }
        true
    }
}

/// A host property matched by a pattern condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    Os,
    Distro,
    Arch,
    Kernel,
    Host,
    /// The running shell's [`ShellFlavor`](crate::shell::ShellFlavor).
    Shell,
}

impl HostKind {
    /// Parses a `#[cond]:` field name. `bin` and env fields are handled separately.
    pub fn from_field(field: &str) -> Option<Self> {
        Some(match field {
            "os" => Self::Os,
            "distro" => Self::Distro,
            "arch" => Self::Arch,
            "kernel" => Self::Kernel,
            "host" => Self::Host,
            "shell" => Self::Shell,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Os => "os",
            Self::Distro => "distro",
            Self::Arch => "arch",
            Self::Kernel => "kernel",
            Self::Host => "host",
            Self::Shell => "shell",
        }
    }

    pub fn current_value(self) -> Option<String> {
        match self {
            Self::Os => Some(HOST_INFO.os.to_string()),
            Self::Distro => HOST_INFO.distro.clone(),
            Self::Arch => Some(HOST_INFO.arch.clone()),
            Self::Kernel => Some(HOST_INFO.kernel.clone()),
            Self::Host => HOST_INFO.host.clone(),
            Self::Shell => Some(resolved_flavor().as_str().to_string()),
        }
    }
}

/// A single compile-time host or binary predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    Host {
        kind: HostKind,
        filters: FiltersOr,
        pattern: String,
    },
    /// One binary name, or `|`-separated alternatives (OR) resolved on `PATH`.
    Bin(String),
}

impl Condition {
    pub fn host(kind: HostKind, pattern: impl Into<String>) -> Self {
        let pattern = pattern.into();
        let filters = FiltersOr::from_patterns(std::slice::from_ref(&pattern));
        Self::Host {
            kind,
            filters,
            pattern,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionEval {
    pub satisfied: bool,
    pub detail: Option<String>,
    pub message: Option<String>,
}

impl Condition {
    pub fn evaluate(&self) -> ConditionEval {
        match self {
            Self::Host {
                kind,
                filters,
                pattern,
            } => {
                let actual = kind.current_value();
                eval_pattern(*kind, filters, pattern, actual.as_deref())
            }
            Self::Bin(name) => {
                for alt in bin_alternatives(name) {
                    if let Ok(path) = which::which(alt) {
                        return ConditionEval {
                            satisfied: true,
                            detail: Some(collapse_tilde(&path)),
                            message: None,
                        };
                    }
                }
                ConditionEval {
                    satisfied: false,
                    detail: None,
                    message: Some(format!("binary '{name}' not found in PATH")),
                }
            }
        }
    }
}

/// A runtime environment predicate. Unset and empty values compare as the same value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EnvCondition {
    Equals { key: String, value: String },
    NotEquals { key: String, value: String },
}

impl EnvCondition {
    pub fn key(&self) -> &str {
        match self {
            Self::Equals { key, .. } | Self::NotEquals { key, .. } => key,
        }
    }

    pub fn evaluate(&self) -> ConditionEval {
        match self {
            Self::Equals { key, value } => {
                let actual = std::env::var(key).unwrap_or_default();
                if actual == *value {
                    ConditionEval {
                        satisfied: true,
                        detail: Some(format!("{key}={actual}")),
                        message: None,
                    }
                } else {
                    ConditionEval {
                        satisfied: false,
                        detail: None,
                        message: Some(format!("requires {key}={value} (current: '{actual}')")),
                    }
                }
            }
            Self::NotEquals { key, value } => {
                let actual = std::env::var(key).unwrap_or_default();
                if actual != *value {
                    ConditionEval {
                        satisfied: true,
                        detail: Some(format!("{key}!={actual}")),
                        message: None,
                    }
                } else {
                    ConditionEval {
                        satisfied: false,
                        detail: None,
                        message: Some(format!("requires {key}!={value} (current: '{actual}')")),
                    }
                }
            }
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvConditions(pub Vec<EnvCondition>);

impl EnvConditions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn satisfied(&self) -> bool {
        self.0.iter().all(|c| c.evaluate().satisfied)
    }

    pub fn extend(&mut self, other: EnvConditions) {
        self.0.extend(other.0);
    }
}

/// Iterates the trimmed, non-empty `|`-separated alternatives of a binary condition.
pub fn bin_alternatives(raw: &str) -> impl Iterator<Item = &str> {
    raw.split('|').map(str::trim).filter(|s| !s.is_empty())
}

fn eval_pattern(
    kind: HostKind,
    filters: &FiltersOr,
    pattern: &str,
    actual: Option<&str>,
) -> ConditionEval {
    let name = kind.label();
    match actual {
        Some(actual) if filters.matches_one(actual) => ConditionEval {
            satisfied: true,
            detail: Some(actual.to_string()),
            message: None,
        },
        Some(actual) => ConditionEval {
            satisfied: false,
            detail: None,
            message: Some(format!("{name} '{actual}' does not match '{pattern}'")),
        },
        None if filters.positives.is_none() => ConditionEval {
            satisfied: true,
            detail: None,
            message: None,
        },
        None => ConditionEval {
            satisfied: false,
            detail: None,
            message: Some(format!("could not determine {name} (requires '{pattern}')")),
        },
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Conditions(pub Vec<Condition>);

impl Conditions {
    pub fn satisfied(&self) -> bool {
        self.0.iter().all(|c| c.evaluate().satisfied)
    }
}

/// Result of parsing `#[cond]:` tokens: compile-time predicates plus runtime env predicates.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParsedConditions {
    pub conditions: Conditions,
    pub env: EnvConditions,
}

#[derive(Debug, Error)]
pub enum ConditionParseError {
    #[error("missing field: {0}")]
    MissingField(&'static str),
    #[error("unsupported field: {0}")]
    UnsupportedField(String),
    #[error("invalid condition: {0}")]
    InvalidCondition(String),
}

impl TryFrom<Vec<&str>> for ParsedConditions {
    type Error = ConditionParseError;

    fn try_from(vec: Vec<&str>) -> Result<Self, Self::Error> {
        let mut conditions = Vec::new();
        let mut env = Vec::new();

        for item in vec {
            let Some(pos) = item.find(&[':', '='][..]) else {
                return Err(ConditionParseError::InvalidCondition(item.to_string()));
            };

            match &item[pos..pos + 1] {
                ":" => {
                    let (key, val) = item.split_once(':').unwrap();
                    if val.is_empty() {
                        return Err(ConditionParseError::InvalidCondition(item.to_string()));
                    }
                    if let Some(kind) = HostKind::from_field(key) {
                        if kind == HostKind::Shell
                            && !val
                                .split(',')
                                .map(str::trim)
                                .all(|token| token.parse::<ShellFlavor>().is_ok())
                        {
                            return Err(ConditionParseError::InvalidCondition(item.to_string()));
                        }
                        conditions.push(Condition::host(kind, val));
                    } else if key == "bin" {
                        let mut any = false;
                        for name in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            if bin_alternatives(name).next().is_none() {
                                continue;
                            }
                            any = true;
                            conditions.push(Condition::Bin(name.to_string()));
                        }
                        if !any {
                            return Err(ConditionParseError::InvalidCondition(item.to_string()));
                        }
                    } else {
                        return Err(ConditionParseError::UnsupportedField(key.to_string()));
                    }
                }
                "=" => {
                    let (key, val) = item.split_once('=').unwrap();
                    let (key, neq) = match key.strip_suffix('!') {
                        Some(key) => (key, true),
                        None => (key, false),
                    };
                    if key.is_empty() {
                        return Err(ConditionParseError::InvalidCondition(item.to_string()));
                    }
                    env.push(if neq {
                        EnvCondition::NotEquals {
                            key: key.to_string(),
                            value: val.to_string(),
                        }
                    } else {
                        EnvCondition::Equals {
                            key: key.to_string(),
                            value: val.to_string(),
                        }
                    });
                }
                _ => unreachable!(),
            }
        }

        Ok(Self {
            conditions: Conditions(conditions),
            env: EnvConditions(env),
        })
    }
}

// ---- FILTERS

/// A single pattern in a [`FiltersOr`]: either an exact string or a prefix stem (from a
/// trailing `*`). Matching is literal; no glob/escape syntax is interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    Exact(String),
    Prefix(String),
}

impl Pattern {
    pub fn matches(&self, candidate: &str) -> bool {
        match self {
            Self::Exact(exact) => candidate == exact,
            Self::Prefix(stem) => candidate.starts_with(stem),
        }
    }
}

/// Comma-separated OR-patterns with `!` negation, shared by `#[cond]` evaluation and tag
/// filtering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FiltersOr {
    /// `None` means no positive constraint (matches all, including untagged `tags = []`).
    pub positives: Option<Vec<Pattern>>,
    pub negatives: Vec<Pattern>,
}

impl FiltersOr {
    /// Builds a filter from comma-separated pattern tokens, trimming and skipping empty ones.
    /// A leading `!` routes a token to `negatives`, a bare `*` among positives drops the
    /// positive constraint, and a trailing `*` produces a prefix pattern.
    pub fn from_patterns(patterns: &[String]) -> Self {
        let mut positives = Vec::new();
        let mut negatives = Vec::new();
        let mut wildcard = false;

        for tok in patterns
            .iter()
            .flat_map(|s| s.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (negated, body) = match tok.strip_prefix('!') {
                Some(body) => (true, body.trim()),
                None => (false, tok),
            };
            if body.is_empty() {
                continue;
            }

            let pattern = || match body.strip_suffix('*') {
                Some(stem) => Pattern::Prefix(stem.to_string()),
                None => Pattern::Exact(body.to_string()),
            };

            if negated {
                negatives.push(pattern());
            } else if body == "*" {
                wildcard = true;
            } else {
                positives.push(pattern());
            }
        }

        Self {
            positives: (!wildcard && !positives.is_empty()).then_some(positives),
            negatives,
        }
    }

    pub fn is_unfiltered(&self) -> bool {
        self.positives.is_none() && self.negatives.is_empty()
    }

    /// Matches a single candidate, e.g. the host OS name for an `os:` condition.
    pub fn matches_one(&self, candidate: &str) -> bool {
        let positive = self
            .positives
            .as_ref()
            .is_none_or(|pats| pats.iter().any(|p| p.matches(candidate)));
        positive && !self.negatives.iter().any(|p| p.matches(candidate))
    }

    /// Matches an action's tags: a positive pattern must match at least one tag, and no
    /// negative pattern may match any tag.
    pub fn matches_all(&self, tags: &[String]) -> bool {
        let positive = self
            .positives
            .as_ref()
            .is_none_or(|pats| tags.iter().any(|t| pats.iter().any(|p| p.matches(t))));
        let negative = self
            .negatives
            .iter()
            .any(|p| tags.iter().any(|t| p.matches(t)));
        positive && !negative
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(patterns: &[&str]) -> FiltersOr {
        FiltersOr::from_patterns(&patterns.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    fn tags(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn bin_condition_parses_pipe_alternatives_within_comma_groups() {
        let conds = ParsedConditions::try_from(vec!["bin:bat | cat,git"]).unwrap();
        assert_eq!(
            conds.conditions,
            Conditions(vec![
                Condition::Bin("bat | cat".into()),
                Condition::Bin("git".into()),
            ])
        );
        assert!(ParsedConditions::try_from(vec!["bin:"]).is_err());
    }

    #[test]
    fn parses_env_equality_and_inequality() {
        let conds = ParsedConditions::try_from(vec!["KEY=value", "NO_SLEEP!=true"]).unwrap();
        assert_eq!(
            conds.env,
            EnvConditions(vec![
                EnvCondition::Equals {
                    key: "KEY".into(),
                    value: "value".into(),
                },
                EnvCondition::NotEquals {
                    key: "NO_SLEEP".into(),
                    value: "true".into(),
                },
            ])
        );
        assert!(conds.conditions.0.is_empty());
        assert!(ParsedConditions::try_from(vec!["!=true"]).is_err());
        assert!(ParsedConditions::try_from(vec!["env:KEY"]).is_err());
    }

    #[test]
    fn host_scope_matches_positional_tokens() {
        assert_eq!(
            HostScope {
                os: Some("unix".into()),
                ..Default::default()
            }
            .matches_current(),
            HOST_INFO.os != "windows"
        );
        assert!(
            HostScope {
                os: Some(HOST_INFO.os.to_string()),
                arch: Some(HOST_INFO.arch.to_ascii_lowercase()),
                ..Default::default()
            }
            .matches_current()
        );
        if let Some(distro) = &HOST_INFO.distro {
            assert!(
                HostScope {
                    distro: Some(distro.to_ascii_lowercase()),
                    ..Default::default()
                }
                .matches_current()
            );
        }
        assert!(
            !HostScope {
                os: Some("not-an-os".into()),
                ..Default::default()
            }
            .matches_current()
        );
    }

    #[test]
    fn env_conditions_treat_unset_as_empty() {
        let key = "COMMANDSHELL_ENV_CONDITION_TEST_UNSET";
        assert!(
            EnvCondition::Equals {
                key: key.into(),
                value: String::new(),
            }
            .evaluate()
            .satisfied
        );
        assert!(
            !EnvCondition::NotEquals {
                key: key.into(),
                value: String::new(),
            }
            .evaluate()
            .satisfied
        );
        assert!(
            !EnvCondition::Equals {
                key: key.into(),
                value: "1".into(),
            }
            .evaluate()
            .satisfied
        );
        assert!(
            EnvCondition::NotEquals {
                key: key.into(),
                value: "1".into(),
            }
            .evaluate()
            .satisfied
        );
    }

    #[test]
    fn one_matches_exact_prefix_and_negation() {
        assert!(filter(&["git"]).matches_one("git"));
        assert!(!filter(&["git"]).matches_one("github"));
        assert!(filter(&["key:*"]).matches_one("key:^g"));
        assert!(!filter(&["key:*"]).matches_one("git"));
        assert!(filter(&["!slow"]).matches_one("git"));
        assert!(!filter(&["!slow"]).matches_one("slow"));
        assert!(!filter(&["git,!slow"]).matches_one("slow"));
        assert!(filter(&[""]).is_unfiltered());
    }

    #[test]
    fn one_matches_literally() {
        // no dot-to-star rewriting
        assert!(filter(&["v1.2"]).matches_one("v1.2"));
        assert!(!filter(&["v1.2"]).matches_one("v1X2"));
        // brackets, braces and backslashes are literal (no glob/escape interpretation)
        for pat in ["key:^[[A", "key:\\C-e", "style:{a}"] {
            assert!(filter(&[pat]).matches_one(pat), "pattern {pat}");
        }
    }

    #[test]
    fn all_requires_a_positive_and_respects_negatives() {
        // bare `*` keeps untagged actions
        assert!(filter(&["*"]).matches_all(&tags(&[])));
        assert!(filter(&["*"]).matches_all(&tags(&["git"])));
        // no positive constraint also matches untagged actions
        assert!(filter(&["!slow"]).matches_all(&tags(&[])));
        assert!(filter(&["git"]).matches_all(&tags(&["git", "key:^g"])));
        assert!(!filter(&["git"]).matches_all(&tags(&["github"])));
        assert!(!filter(&["git"]).matches_all(&tags(&[])));
        assert!(filter(&["!slow"]).matches_all(&tags(&["git"])));
        assert!(!filter(&["!slow"]).matches_all(&tags(&["git", "slow"])));
        // `!*` excludes anything carrying at least one tag
        assert!(!filter(&["!*"]).matches_all(&tags(&["git"])));
        assert!(filter(&["!*"]).matches_all(&tags(&[])));
        assert!(!filter(&["key:*"]).matches_all(&tags(&["git"])));
    }
}
