//! Condition and dependency findings for action installation, catalog filtering, and doctor.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::conditions::{Condition, HostKind};

use super::manifest::{ActionConditions, ActionManifest};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "details")]
pub enum ConditionResult {
    Passed {
        detail: Option<String>,
    },
    /// Host mismatch (`shell` condition); action host scope is otherwise checked via ID prefix.
    Incompatible {
        message: String,
    },
    /// Required dependency is missing (`bin`); fixable by the user.
    MissingRequired {
        message: String,
        suggested_command: Option<String>,
    },
    /// Optional/advisory dependency or env condition is unmet; does not block install.
    MissingOptional {
        message: String,
        suggested_command: Option<String>,
    },
}

fn non_empty_hint(hint: Option<&str>) -> Option<String> {
    hint.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyReport {
    pub system_checks: BTreeMap<String, ConditionResult>,
    pub command_checks: BTreeMap<String, ConditionResult>,
    pub env_checks: BTreeMap<String, ConditionResult>,
}

impl DependencyReport {
    fn results(&self) -> impl Iterator<Item = (&str, &ConditionResult)> {
        [&self.system_checks, &self.command_checks, &self.env_checks]
            .into_iter()
            .flat_map(|checks| checks.iter().map(|(name, res)| (name.as_str(), res)))
    }

    pub fn is_incompatible(&self) -> bool {
        self.results()
            .any(|(_, res)| matches!(res, ConditionResult::Incompatible { .. }))
    }

    pub fn has_missing_required(&self) -> bool {
        self.results()
            .any(|(_, res)| matches!(res, ConditionResult::MissingRequired { .. }))
    }

    pub fn has_missing_optional(&self) -> bool {
        self.results()
            .any(|(_, res)| matches!(res, ConditionResult::MissingOptional { .. }))
    }

    /// `(name, message)` for every host/platform incompatibility.
    pub fn incompatibilities(&self) -> Vec<(&str, &str)> {
        self.results()
            .filter_map(|(name, res)| match res {
                ConditionResult::Incompatible { message } => Some((name, message.as_str())),
                _ => None,
            })
            .collect()
    }

    /// `(name, message, suggested command)` for every missing required dependency.
    pub fn missing_required(&self) -> Vec<(&str, &str, Option<&str>)> {
        self.results()
            .filter_map(|(name, res)| match res {
                ConditionResult::MissingRequired {
                    message,
                    suggested_command,
                } => Some((name, message.as_str(), suggested_command.as_deref())),
                _ => None,
            })
            .collect()
    }

    /// `(name, message, suggested command)` for every missing optional/advisory dependency.
    pub fn missing_optional(&self) -> Vec<(&str, &str, Option<&str>)> {
        self.results()
            .filter_map(|(name, res)| match res {
                ConditionResult::MissingOptional {
                    message,
                    suggested_command,
                } => Some((name, message.as_str(), suggested_command.as_deref())),
                _ => None,
            })
            .collect()
    }
}

/// Evaluates shell conditions, binary dependencies, and environment variable conditions.
pub fn evaluate_action_conditions(conditions: &ActionConditions) -> DependencyReport {
    let mut report = DependencyReport::default();

    eval_shell_condition(conditions, &mut report);

    for bin in conditions.bin_requirements() {
        let eval = Condition::Bin(bin.name.clone()).evaluate();
        let res = if eval.satisfied {
            ConditionResult::Passed {
                detail: eval.detail,
            }
        } else {
            let mut msg = eval
                .message
                .unwrap_or_else(|| format!("binary '{}' not found in PATH", bin.name));
            if let Some(notes) = bin.notes.as_deref().filter(|n| !n.is_empty()) {
                msg.push_str(&format!(" ({notes})"));
            }
            let suggested_command = non_empty_hint(bin.install.as_deref());
            if bin.required {
                ConditionResult::MissingRequired {
                    message: msg,
                    suggested_command,
                }
            } else {
                ConditionResult::MissingOptional {
                    message: msg,
                    suggested_command,
                }
            }
        };
        report.command_checks.insert(bin.name, res);
    }

    for req in conditions.env_requirements() {
        let eval = req.condition.evaluate();
        let key = req.condition.key().to_string();
        let res = if eval.satisfied {
            ConditionResult::Passed {
                detail: eval.detail,
            }
        } else {
            let mut msg = eval
                .message
                .unwrap_or_else(|| format!("requires env condition for {key}"));
            if let Some(notes) = req.notes.as_deref().filter(|n| !n.is_empty()) {
                msg.push_str(&format!(" ({notes})"));
            }
            if req.required {
                ConditionResult::MissingRequired {
                    message: msg,
                    suggested_command: None,
                }
            } else {
                ConditionResult::MissingOptional {
                    message: msg,
                    suggested_command: None,
                }
            }
        };
        report.env_checks.insert(key, res);
    }

    report
}

/// Dependency findings for one member (`<pack>/<sub-id>`) of a multi-action pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubActionCheck {
    /// Flat remote action ID, `<pack>/<sub-id>`.
    pub id: String,
    pub desc: String,
    /// Conditions declared by the sub-action itself, without the pack's.
    pub dependencies: DependencyReport,
}

impl SubActionCheck {
    /// Whether this member exposes problems (`scan` still lists it: `bin`/`env` never skip).
    pub fn has_issues(&self) -> bool {
        self.dependencies.is_incompatible() || self.dependencies.has_missing_required()
    }
}

/// Evaluates the `[actions.<sub-id>.conditions]` of every pack member; empty for a
/// single-action entry. Members are evaluated on their own conditions; pack visibility
/// depends only on the pack ID's host prefix.
pub fn evaluate_pack_members(id: &str, manifest: &ActionManifest) -> Vec<SubActionCheck> {
    manifest
        .actions
        .iter()
        .map(|(sub_id, sub)| SubActionCheck {
            id: format!("{id}/{sub_id}"),
            desc: sub.desc.clone(),
            dependencies: evaluate_action_conditions(&sub.conditions),
        })
        .collect()
}

fn eval_shell_condition(conditions: &ActionConditions, report: &mut DependencyReport) {
    let pattern = conditions.shell.trim();
    if pattern.is_empty() {
        return;
    }
    let cond = Condition::host(HostKind::Shell, pattern);
    let eval = cond.evaluate();
    let res = if eval.satisfied {
        ConditionResult::Passed {
            detail: eval.detail,
        }
    } else {
        ConditionResult::Incompatible {
            message: eval
                .message
                .unwrap_or_else(|| "shell condition not satisfied".to_string()),
        }
    };
    report.system_checks.insert("shell".to_string(), res);
}
