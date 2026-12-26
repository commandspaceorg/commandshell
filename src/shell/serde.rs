//! Serde representation of a declared [`Shell`].
//!
//! Deserializes from a kind name (`"zsh"`) or from a pinned executable
//! (`{ kind = "zsh", path = "/opt/zsh/bin/zsh" }`).

use std::path::PathBuf;

use ::serde::{Deserialize, Serialize};
use cba::bath::collapse_tilde;

use super::{Shell, ShellKind};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum ShellRepr {
    Pinned { kind: String, path: PathBuf },
    Kind(String),
}

impl TryFrom<ShellRepr> for Shell {
    type Error = String;

    fn try_from(repr: ShellRepr) -> Result<Self, Self::Error> {
        match repr {
            ShellRepr::Kind(name) => Ok(Shell {
                kind: ShellKind::from_name(&name).ok_or_else(|| unknown_shell(&name))?,
                path: None,
            }),
            ShellRepr::Pinned { kind, path } => {
                if path.is_relative() {
                    return Err(format!(
                        "shell path '{}' must be absolute",
                        collapse_tilde(&path)
                    ));
                }
                Ok(Shell {
                    kind: ShellKind::from_name(&kind).ok_or_else(|| unknown_shell(&kind))?,
                    path: Some(path),
                })
            }
        }
    }
}

impl From<Shell> for ShellRepr {
    fn from(shell: Shell) -> Self {
        match shell.path {
            Some(path) => ShellRepr::Pinned {
                kind: shell.kind.to_string(),
                path,
            },
            None => ShellRepr::Kind(shell.kind.to_string()),
        }
    }
}

fn unknown_shell(name: &str) -> String {
    format!(
        "unknown shell '{name}': expected zsh, bash, fish, posix, sh, dash, ash, ksh, mksh, pdksh, pwsh, powershell, or cmd"
    )
}
