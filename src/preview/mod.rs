#![allow(dead_code)]

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Configured usage source for an action (`#[help]` / `help = "..."`).
#[derive(Default, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HelpSource {
    /// No help configured (omitted); inherits bound remote help.
    #[default]
    None,
    /// Shell command template; `{}` expands to the resolved action command.
    Command(String),
    /// File-backed usage source (`help = "@path"`).
    File(PathBuf),
}

impl HelpSource {
    /// Whether no usage source is configured.
    pub fn is_none(&self) -> bool {
        matches!(self, HelpSource::None)
    }

    /// Resolve a relative file source against its declaring file's directory.
    pub fn resolve_relative(&mut self, base_dir: &Path) {
        if let HelpSource::File(path) = self
            && path.is_relative()
        {
            *path = base_dir.join(&*path);
        }
    }

    /// Human-readable description for preview metadata.
    pub fn label(&self, display_path: impl FnOnce(&Path) -> String) -> String {
        match self {
            HelpSource::None => "none".to_string(),
            HelpSource::Command(template) => template.clone(),
            HelpSource::File(path) => format!("@{}", display_path(path)),
        }
    }
}

impl fmt::Display for HelpSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HelpSource::None => f.write_str("none"),
            HelpSource::Command(template) => f.write_str(template),
            HelpSource::File(path) => write!(f, "@{}", path.display()),
        }
    }
}

/// see [crate::scan::parse_source::add_source]
impl FromStr for HelpSource {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() {
            return Err("help cannot be empty".to_string());
        }
        match s.strip_prefix('@') {
            Some(path) => {
                if path.is_empty() {
                    Err("help file path cannot be empty".to_string())
                } else {
                    Ok(HelpSource::File(PathBuf::from(path)))
                }
            }
            None => Ok(HelpSource::Command(s.to_string())),
        }
    }
}

impl Serialize for HelpSource {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            HelpSource::None => Err(serde::ser::Error::custom(
                "HelpSource::None cannot be serialized directly; use skip_serializing_if",
            )),
            _ => serializer.serialize_str(&self.to_string()),
        }
    }
}

impl<'de> Deserialize<'de> for HelpSource {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

/// A preview lens: one view of the highlighted action or view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PreviewLens {
    #[default]
    Summary,
    Metadata,
    Usage,
    Source,
}

impl PreviewLens {
    /// Canonical lens order used for cycling.
    pub const ALL: [PreviewLens; 4] = [
        PreviewLens::Summary,
        PreviewLens::Metadata,
        PreviewLens::Usage,
        PreviewLens::Source,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PreviewLens::Summary => "summary",
            PreviewLens::Metadata => "metadata",
            PreviewLens::Usage => "usage",
            PreviewLens::Source => "source",
        }
    }
}

impl std::fmt::Display for PreviewLens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PreviewLens {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "summary" => Ok(PreviewLens::Summary),
            "metadata" => Ok(PreviewLens::Metadata),
            "usage" => Ok(PreviewLens::Usage),
            "source" => Ok(PreviewLens::Source),
            _ => Err(format!("Unknown preview lens {s}")),
        }
    }
}
