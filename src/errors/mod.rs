pub mod is_allowed;

use cba::bath::collapse_tilde;
use matchmaker::MatchError;
use std::{fmt, io, path::PathBuf};
use thiserror::Error;

use crate::{conditions::ConditionParseError, scan::parse::ParseSourceState};

/// A single problem found while scanning, parsing or merging views.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanDiagnostic {
    /// File or directory the problem originates from.
    pub path: PathBuf,
    /// Stage which reported the problem, e.g. `config` or `inclusion`.
    pub context: Option<String>,
    pub message: String,
}

/// Diagnostics accumulated over a whole scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanReport {
    pub errors: Vec<ScanDiagnostic>,
}

impl ScanReport {
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn len(&self) -> usize {
        self.errors.len()
    }

    /// Record a diagnostic. An empty `context` is stored as `None`.
    pub fn push(&mut self, path: impl Into<PathBuf>, context: &str, message: impl Into<String>) {
        self.errors.push(ScanDiagnostic {
            path: path.into(),
            context: (!context.is_empty()).then(|| context.to_string()),
            message: message.into(),
        });
    }
}

impl fmt::Display for ScanReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} scan error(s):", self.errors.len())?;
        for d in &self.errors {
            write!(f, "\n  {}", collapse_tilde(&d.path))?;
            if let Some(context) = &d.context {
                write!(f, " [{context}]")?;
            }
            write!(f, ": {}", d.message)?;
        }
        Ok(())
    }
}

#[derive(Error, Debug)]
pub enum ParseSourceError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("error parsing alias (line {0}): {1}")]
    ParseAlias(usize, String),
    #[error("error parsing attribute (line {0}): {1}")]
    ParseAttr(usize, String),
    #[error("expected attribute or action definition (line {0}): {1}")]
    Unexpected(usize, String),
    #[error("error adding action (line {0}): {1}")]
    AddActionError(usize, #[source] AddActionError),
    #[error("Unexpected end of file encountered while still expecting: {0}")]
    UnexpectedEnd(ParseSourceState),
    #[error("Invalid condition (line {0}): {1}")]
    SysConditionParseError(usize, #[source] ConditionParseError),
}

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    Io(#[from] std::io::Error),

    #[error("Failed to parse config: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("Invalid [postprocessors]: {0}")]
    InvalidPostprocessor(String),

    #[error("Invalid tag: {0}")]
    InvalidTag(String),

    #[error("Invalid opt: {0}")]
    InvalidOpt(String),
}

#[derive(Error, Debug)]
pub enum ParseViewError {
    #[error("Invalid alias: '{0}' at '{1}'")]
    InvalidAlias(String, char),
    #[error("View name cannot start with underscore: {0} has name {1}")]
    ViewLeadingUnderscore(String, String),
    #[error("Invalid name: '{0}' at '{1}'")]
    InvalidName(String, char),
    #[error("Empty name: '{0}'")]
    EmptyName(String),
    #[error("Invalid opt: '{0}' at '{1}'")]
    InvalidOpt(String, String),
}

#[derive(Error, Debug)]
pub enum ParseActionBinError {
    #[error("Invalid prefix '{0}' in name: '{1}'")]
    InvalidPrefix(char, String),
    #[error("Invalid name: '{0}' at '{1}'")]
    InvalidName(String, char),
    #[error("Invalid opt: '{0}' at '{1}'")]
    InvalidOpt(String, String),
}

// --- utils ----

#[derive(Debug, Error)]
pub enum RewriteError {
    #[error("IO error on file {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("IO error writing line {line} in file {path:?}: {source}")]
    WriteError {
        path: PathBuf,
        line: usize,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, Error)]
pub enum SubstitutionError {
    #[error("invalid character '{0}'")]
    InvalidChar(char),
    #[error("view not found: {0}")]
    ViewNotFound(String),
    #[error("action not found: {0} in view {1}")]
    ActionNotFound(String, String),
    #[error("action '{0}' is an inline command and has no shell name to reference")]
    IsCmd(String),
}

#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("Process error: {0}")]
    Process(#[from] RewriteError),

    #[error("Could not clear directory: {0}")]
    ClearDirFailed(PathBuf),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum AddActionError {
    #[error("Duplicate key: {0}")]
    DuplicateAction(String),

    #[error("Invalid description for {0}: {1}")]
    InvalidDesc(String, String),

    #[error("Invalid action {0}: {1}")]
    InvalidAction(String, String),
}

#[derive(Debug, Error)]
pub enum RunError {
    #[error("View not found: {0}")]
    ViewNotFound(String),
    #[error("Action not found: {0} in {1}")]
    ActionNotFound(String, String),
    #[error("Match err: {0}")]
    MatchError(#[from] MatchError),
}
