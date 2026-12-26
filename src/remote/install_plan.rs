//! Single-action download inspection report (for `commandshell download --json` and CLI prompts).

use serde::{Deserialize, Serialize};

use super::findings::{DependencyReport, SubActionCheck};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadCheckReport {
    pub id: String,
    pub name: Option<String>,
    pub desc: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    pub version: Option<String>,
    pub authors: Vec<String>,
    pub license: Option<String>,
    pub tags: Vec<String>,
    pub exec_kind: String,
    pub exec_preview: String,
    pub opts: Vec<String>,
    pub sha256: String,
    pub resolved_url: String,
    pub is_official: bool,
    pub official_repo: String,
    pub already_installed: bool,
    pub installed_version: Option<String>,
    pub dependencies: DependencyReport,
    /// Per-member findings for a pack (`<pack>/<sub-id>`); empty for a single action.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_actions: Vec<SubActionCheck>,
    pub all_green: bool,
}
