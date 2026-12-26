//! Serde representations of manifest condition declarations.
//!
//! `action.toml` accepts both bare strings and tables for `bin` entries, and both
//! bare strings and eq/neq tables for `env` entries. These DTOs isolate that
//! on-disk shape from the normalized requirement types used for evaluation.

use serde::{Deserialize, Serialize};

use crate::conditions::EnvCondition;

/// `bin = ["git"]` or `bin = [{ name = "git", ... }]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BinCondition {
    Name(String),
    Detailed(BinSpec),
}

impl BinCondition {
    pub fn name(&self) -> &str {
        match self {
            Self::Name(name) => name,
            Self::Detailed(spec) => &spec.name,
        }
    }

    pub fn install(&self) -> Option<&str> {
        match self {
            Self::Name(_) => None,
            Self::Detailed(spec) => spec.install.as_deref(),
        }
    }

    pub fn notes(&self) -> Option<&str> {
        match self {
            Self::Name(_) => None,
            Self::Detailed(spec) => spec.notes.as_deref(),
        }
    }

    pub fn min_version(&self) -> Option<&str> {
        match self {
            Self::Name(_) => None,
            Self::Detailed(spec) => spec.min_version.as_deref(),
        }
    }

    pub fn required(&self) -> bool {
        match self {
            Self::Name(_) => true,
            Self::Detailed(spec) => spec.required,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BinSpec {
    pub name: String,
    #[serde(
        default,
        alias = "install_cmd",
        skip_serializing_if = "Option::is_none"
    )]
    pub install: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
}

/// `env.KEY = "value"` or `env.KEY = { equals/not_equals = ... }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EnvConditionSpec {
    /// Exact value match (e.g. `XDG_SESSION_TYPE = "wayland"`).
    Equals(String),
    /// Eq/neq condition with optional metadata (`required`, `notes`).
    Spec(EnvSpec),
}

impl EnvConditionSpec {
    pub(super) fn condition(&self, key: &str) -> Option<EnvCondition> {
        match self {
            Self::Equals(value) => Some(EnvCondition::Equals {
                key: key.to_string(),
                value: value.clone(),
            }),
            Self::Spec(spec) => {
                if let Some(value) = &spec.equals {
                    Some(EnvCondition::Equals {
                        key: key.to_string(),
                        value: value.clone(),
                    })
                } else {
                    spec.not_equals
                        .as_ref()
                        .map(|value| EnvCondition::NotEquals {
                            key: key.to_string(),
                            value: value.clone(),
                        })
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_equals: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
}

pub(super) fn default_true() -> bool {
    true
}
