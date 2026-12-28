//! Shell identity, script dialects, and shell invocation.

mod dialect;
mod exec;
mod serde;

pub use dialect::Dialect;
pub use exec::build_shell_command;

/// Environment variable exporting the resolved shell executable path to actions.
pub const SHELL_ENV: &str = "COMMANDSHELL_SHELL";

use std::path::{Path, PathBuf};

use self::serde::ShellRepr;
use ::serde::{Deserialize, Serialize};
use anyhow::anyhow;

use crate::cli::config::cfg;

pub use cba::broc::ShellFlavor;
use cba::broc::shell_quote_with;

impl Dialect {
    /// Single-quote `s` for this dialect.
    ///
    /// Lives here rather than in `dialect.rs` because `build.rs` compiles that
    /// file without `cba`.
    pub fn quote(self, s: &str) -> String {
        shell_quote_with(s, self.shell().flavor())
    }

    /// The shell this dialect is generated for.
    pub fn shell(self) -> ShellKind {
        match self {
            Dialect::Zsh => ShellKind::Zsh,
            Dialect::Bash => ShellKind::Bash,
            Dialect::Fish => ShellKind::Fish,
            Dialect::Posix => ShellKind::Posix,
        }
    }
}

/// A shell whose execution and quoting behavior commandshell knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Zsh,
    Bash,
    Fish,
    Posix,
    PowerShell,
    Cmd,
}

impl ShellKind {
    /// Identify the shell named `name` (case-insensitive): an executable
    /// basename (`zsh`, `sh`, `pwsh.exe`, …) or a declared dialect name
    /// (`posix`).
    ///
    /// Unknown names (nushell, tcsh, …) are `None`: commandshell can neither
    /// generate artifacts for them nor evaluate their `shell:` conditions.
    pub fn from_name(name: &str) -> Option<ShellKind> {
        let name = name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        Some(match name {
            "zsh" => ShellKind::Zsh,
            "bash" => ShellKind::Bash,
            "fish" => ShellKind::Fish,
            "posix" | "sh" | "dash" | "ash" | "ksh" | "mksh" | "pdksh" => ShellKind::Posix,
            "pwsh" | "powershell" => ShellKind::PowerShell,
            "cmd" => ShellKind::Cmd,
            _ => return None,
        })
    }

    /// The login shell (`$SHELL`), `None` when commandshell does not know it.
    pub fn current() -> Option<ShellKind> {
        ShellKind::from_name(&cba::broc::current_shell())
    }

    /// The executable that runs this shell's commands.
    pub fn binary(self) -> &'static str {
        match self {
            ShellKind::Zsh => "zsh",
            ShellKind::Bash => "bash",
            ShellKind::Fish => "fish",
            ShellKind::Posix => "sh",
            ShellKind::PowerShell => "pwsh",
            ShellKind::Cmd => "cmd",
        }
    }

    /// The dialect generated for this shell, `None` when commandshell does not
    /// generate scripts for it.
    pub fn dialect(self) -> Option<Dialect> {
        match self {
            ShellKind::Zsh => Some(Dialect::Zsh),
            ShellKind::Bash => Some(Dialect::Bash),
            ShellKind::Fish => Some(Dialect::Fish),
            ShellKind::Posix => Some(Dialect::Posix),
            ShellKind::PowerShell | ShellKind::Cmd => None,
        }
    }

    /// The quoting/syntax family this shell belongs to.
    pub fn flavor(self) -> ShellFlavor {
        match self {
            ShellKind::Fish => ShellFlavor::Fish,
            ShellKind::PowerShell => ShellFlavor::PowerShell,
            ShellKind::Cmd => ShellFlavor::Cmd,
            ShellKind::Zsh | ShellKind::Bash | ShellKind::Posix => ShellFlavor::Posix,
        }
    }

    /// The flag that makes this shell run a command string.
    pub fn arg(self) -> &'static str {
        match self {
            ShellKind::PowerShell => "-Command",
            ShellKind::Cmd => "/C",
            ShellKind::Zsh | ShellKind::Bash | ShellKind::Fish | ShellKind::Posix => "-c",
        }
    }
}

impl std::fmt::Display for ShellKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ShellKind::Zsh => "zsh",
            ShellKind::Bash => "bash",
            ShellKind::Fish => "fish",
            ShellKind::Posix => "posix",
            ShellKind::PowerShell => "pwsh",
            ShellKind::Cmd => "cmd",
        })
    }
}

/// A declared shell: its kind, and the executable when one is pinned.
///
/// Deserializes from a kind name (`"zsh"`) or from a pinned executable
/// (`{ kind = "zsh", path = "/opt/zsh/bin/zsh" }`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "ShellRepr", into = "ShellRepr")]
pub struct Shell {
    pub kind: ShellKind,
    /// The executable to run; `None` resolves it from `$SHELL` or `PATH`.
    pub path: Option<PathBuf>,
}

/// A resolved shell: the kind and the executable that runs it.
#[derive(Debug, Clone)]
pub struct ShellCmd {
    pub kind: ShellKind,
    pub path: PathBuf,
}

/// The kind configured for this process, `$SHELL`'s when none is configured.
fn configured_kind() -> Option<ShellKind> {
    cfg()
        .default_shell
        .as_ref()
        .map(|shell| shell.kind)
        .or_else(ShellKind::current)
}

/// The configured shell with its executable, resolving a bare kind on demand.
fn configured_shell() -> Option<Shell> {
    let pref = cfg().default_shell.clone();
    match &pref {
        Some(shell) if shell.path.is_some() => pref,
        _ => resolve(None, pref),
    }
}

fn unsupported_shell() -> anyhow::Error {
    anyhow!(
        "$SHELL '{}' is not a supported shell: pass --shell <zsh|bash|fish|posix> or set `default_shell`",
        cba::broc::SHELL[0]
    )
}

/// The shell to execute actions and evaluate `shell:` conditions with.
pub fn resolved() -> anyhow::Result<ShellCmd> {
    let shell = configured_shell().ok_or_else(unsupported_shell)?;
    let path = shell.path.ok_or_else(|| {
        anyhow!(
            "shell '{}' is not in PATH: install it or pin it with `default_shell = {{ kind = \"{}\", path = \"...\" }}`",
            shell.kind,
            shell.kind
        )
    })?;
    Ok(ShellCmd {
        kind: shell.kind,
        path,
    })
}

/// The resolved shell kind (`default_shell` or `$SHELL`).
pub fn resolved_kind() -> anyhow::Result<ShellKind> {
    configured_kind().ok_or_else(unsupported_shell)
}

/// The artifact dialect of the resolved shell.
pub fn resolved_dialect() -> anyhow::Result<Dialect> {
    let kind = resolved_kind()?;
    kind.dialect().ok_or_else(|| {
        anyhow!(
            "shell '{kind}' has no supported dialect: pass --shell <zsh|bash|fish|posix> or set `default_shell`"
        )
    })
}

/// The quoting/syntax family of the resolved shell: the configured kind's,
/// `$SHELL`'s when nothing is configured, `posix` when even that is unknown.
pub fn resolved_flavor() -> ShellFlavor {
    configured_kind().map_or(ShellFlavor::Posix, ShellKind::flavor)
}

/// Choose the shell for this process: `flag`, then `default_shell`, then
/// `$SHELL`.
///
/// Called from `main` before the config is installed. Never fails: when the
/// chosen kind's executable is neither `$SHELL` nor on `PATH`, the returned
/// [`Shell`] has no `path` and [`resolved`] reports it. A pinned `path` is kept
/// when the flag asks for the same kind.
pub fn resolve(flag: Option<Dialect>, pref: Option<Shell>) -> Option<Shell> {
    let current = ShellKind::current();
    let Some(kind) = flag
        .map(Dialect::shell)
        .or(pref.as_ref().map(|shell| shell.kind))
    else {
        return current.map(|kind| Shell {
            kind,
            path: Some(cba::broc::SHELL[0].clone().into()),
        });
    };

    let path = pref
        .filter(|shell| shell.kind == kind)
        .and_then(|shell| shell.path)
        .or_else(|| (current == Some(kind)).then(|| cba::broc::SHELL[0].clone().into()))
        .or_else(|| which::which(kind.binary()).ok());
    Some(Shell { kind, path })
}

/// Where a source file's contents are emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceTarget {
    /// Only into the artifact of one dialect (`.zshrc`, `.bashrc`, `.fish`).
    Shell(Dialect),
    /// Into every POSIX-family artifact (`.src`), never fish.
    Shared,
}

impl SourceTarget {
    /// Whether this target's contents are emitted into `dialect`'s artifact.
    pub fn includes(self, dialect: Dialect) -> bool {
        match self {
            SourceTarget::Shell(target) => target == dialect,
            SourceTarget::Shared => dialect != Dialect::Fish,
        }
    }

    /// Whether source scanning covers this target for `dialect`.
    ///
    /// Fish source files need a block grammar (`function name … end`) the
    /// source scanner does not implement, so they are routed to
    /// [`Dialect::Fish`] but skipped during discovery.
    pub fn scannable_for(self, dialect: Dialect) -> bool {
        self.includes(dialect) && self != SourceTarget::Shell(Dialect::Fish)
    }
}

/// Where the file at `path` is emitted, `None` when it is not a source file.
pub fn source_target(path: &Path) -> Option<SourceTarget> {
    match path.extension()?.to_str()? {
        "src" => Some(SourceTarget::Shared),
        ext => Dialect::from_source_ext(ext).map(SourceTarget::Shell),
    }
}
