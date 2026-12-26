//! Shell script dialects: the flavors artifacts are generated for.

use std::fmt;
use std::path::Path;

use clap::ValueEnum;

/// The shell script flavor an artifact is generated for.
///
/// Every artifact is keyed by dialect (`views.<d>`, `source.<d>`), so several
/// shell setups coexist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Dialect {
    Zsh,
    Bash,
    Fish,
    Posix,
}

impl fmt::Display for Dialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Dialect::Zsh => "zsh",
            Dialect::Bash => "bash",
            Dialect::Fish => "fish",
            Dialect::Posix => "posix",
        })
    }
}

impl Dialect {
    /// The dialect a source file extension belongs to (`.zshrc` → `zshrc`).
    pub fn from_source_ext(ext: &str) -> Option<Dialect> {
        match ext {
            "zshrc" => Some(Dialect::Zsh),
            "bashrc" => Some(Dialect::Bash),
            "fish" => Some(Dialect::Fish),
            _ => None,
        }
    }

    /// The snippet that puts `bins` on `PATH` and loads `source`.
    pub fn init_snippet(self, bins: &Path, source: &Path) -> String {
        let bins = bins.to_string_lossy();
        let source = source.to_string_lossy();
        match self {
            Dialect::Fish => format!("set -gx PATH \"{bins}\" $PATH\nsource \"{source}\""),
            Dialect::Posix => format!("export PATH=\"{bins}:$PATH\"\n. \"{source}\""),
            Dialect::Zsh | Dialect::Bash => {
                format!("export PATH=\"{bins}:$PATH\"\nsource \"{source}\"")
            }
        }
    }
}
