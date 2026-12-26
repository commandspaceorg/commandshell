//! Action manifests, online registry index, and local `remote/manifest.toml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use cba::bath::collapse_tilde;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::compile::opts::RunOpts;
use crate::conditions::{EnvCondition, EnvConditions, HostScope, OS_TOKENS};
use crate::preview::HelpSource;
use crate::shell::ShellFlavor;

pub use super::serde::{BinCondition, BinSpec, EnvConditionSpec, EnvSpec};

pub const OFFICIAL_REPO: &str = "https://github.com/commandspaceorg/actions";
pub const DEFAULT_SITE_URL: &str = "https://commandspace.squirreljetpacks.workers.dev";
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

pub fn site_url() -> &'static str {
    option_env!("COMMANDSPACE_SITE_URL")
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SITE_URL)
}

pub fn official_registry_index_url() -> String {
    format!("{}/registry/index.json", site_url())
}

fn split_action_id(id: &str) -> (&str, Option<&str>) {
    match id.rsplit_once('.') {
        Some((prefix, slug)) => (slug, Some(prefix)),
        None => (id, None),
    }
}

fn validate_slug(id: &str, slug: &str) -> Result<()> {
    if slug.is_empty() {
        bail!("action id '{id}' cannot be empty after its host prefix");
    }
    let mut chars = slug.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        bail!("action id '{id}' must start with a lowercase letter or digit");
    }
    if let Some(bad) = chars.find(|c| !c.is_ascii_lowercase() && !c.is_ascii_digit() && *c != '-') {
        bail!(
            "action id '{id}' contains invalid character '{bad}' \
             (allowed: a-z, 0-9, '-')"
        );
    }
    Ok(())
}

fn validate_scope_token(id: &str, kind: &str, token: &str) -> Result<()> {
    if !token
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        bail!("action id '{id}' has invalid {kind} token '{token}'");
    }
    Ok(())
}

fn parse_host_scope(id: &str) -> Result<HostScope> {
    let (_, prefix) = split_action_id(id);
    let Some(prefix) = prefix else {
        return Ok(HostScope::default());
    };
    let parts: Vec<&str> = prefix.split(',').collect();
    if parts.len() > 3 {
        bail!("action id '{id}' may have at most os, arch, and distro host prefix fields");
    }
    let token = |i: usize| parts.get(i).copied().filter(|s| !s.is_empty());
    let os = token(0);
    let arch = token(1);
    let distro = token(2);
    if let Some(os) = os
        && !OS_TOKENS.contains(&os)
    {
        bail!(
            "action id '{id}' has invalid os token '{os}' (allowed: {})",
            OS_TOKENS.join(", ")
        );
    }
    if let Some(arch) = arch {
        validate_scope_token(id, "arch", arch)?;
    }
    if let Some(distro) = distro {
        validate_scope_token(id, "distro", distro)?;
    }
    if os.is_none() && arch.is_none() && distro.is_none() {
        bail!("action id '{id}' has an empty host prefix");
    }
    Ok(HostScope {
        os: os.map(str::to_string),
        arch: arch.map(str::to_string),
        distro: distro.map(str::to_string),
    })
}

/// Validates an action or pack ID: `<os>,<arch>,<distro>.<slug>` with empty
/// positional fields allowed, e.g. `,,ubuntu.id` or `linux,x86_64.id`.
pub fn validate_action_id(id: &str) -> Result<()> {
    if id.is_empty() {
        bail!("action id cannot be empty");
    }
    let (slug, _) = split_action_id(id);
    validate_slug(id, slug)?;
    parse_host_scope(id)?;
    Ok(())
}

/// Validates a pack sub-action ID (plain slug, no host prefix).
pub fn validate_subaction_id(id: &str) -> Result<()> {
    if id.is_empty() {
        bail!("action id cannot be empty");
    }
    if id.contains('.') {
        bail!("sub-action id '{id}' must not contain a host prefix");
    }
    validate_slug(id, id)
}

/// Whether the action/pack ID host prefix matches this machine.
pub fn is_host_compatible_id(id: &str) -> bool {
    parse_host_scope(id).is_ok_and(|scope| scope.matches_current())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// If `cmd` starts with `@`, returns the relative script entrypoint path inside `actions/<id>/`.
pub fn script_entry(cmd: &str) -> Option<&str> {
    cmd.strip_prefix('@')
}

/// Validates a relative script/file path inside `actions/<id>/` (no `..` or absolute paths).
pub fn validate_rel_file(rel: &str) -> Result<()> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') || rel.contains('\0') {
        bail!("invalid relative file path '{rel}'");
    }
    if rel
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        bail!("invalid relative file path '{rel}'");
    }
    Ok(())
}

/// Validates that every flag in `opts` is a supported remote opt
/// (`prompt`/`ii`, `ka`/`keep-alive`, `bg`/`copy`, `RW`) and non-conflicting.
pub fn validate_remote_opts(opts: &[String]) -> Result<RunOpts> {
    let mut run = RunOpts::default();
    for flag in opts {
        let lower = flag.to_ascii_lowercase();
        if lower == "rw" || lower == "rewrite" {
            continue;
        }
        let allowed = matches!(
            lower.as_str(),
            "prompt" | "ii" | ">" | "ka" | "keep-alive" | "bg" | "copy"
        );
        if !allowed {
            bail!("unsupported remote opt '{flag}' (allowed: prompt, ka, bg, RW)");
        }
        match run.apply_flag(flag) {
            Ok(true) => {}
            Ok(false) => bail!("unrecognized remote opt '{flag}'"),
            Err(bad) => bail!("conflicting remote opt '{bad}'"),
        }
    }
    Ok(run)
}

// ---------------------------------------------------------------------------
// Shared condition types
// ---------------------------------------------------------------------------

/// A bin condition plus its install/diagnostic metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinRequirement {
    pub name: String,
    pub install: Option<String>,
    pub notes: Option<String>,
    pub min_version: Option<String>,
    pub required: bool,
}

impl From<&BinCondition> for BinRequirement {
    fn from(bin: &BinCondition) -> Self {
        match bin {
            BinCondition::Name(name) => Self {
                name: name.clone(),
                install: None,
                notes: None,
                min_version: None,
                required: true,
            },
            BinCondition::Detailed(spec) => Self {
                name: spec.name.clone(),
                install: spec.install.clone(),
                notes: spec.notes.clone(),
                min_version: spec.min_version.clone(),
                required: spec.required,
            },
        }
    }
}

/// A normalized env condition plus its diagnostic metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvRequirement {
    pub condition: EnvCondition,
    pub notes: Option<String>,
    pub required: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionConditions {
    /// Shell flavor(s) the inline `cmd` is written for: `posix`, `fish`, `powershell`, `cmd`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shell: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bin: Vec<BinCondition>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, EnvConditionSpec>,
}

impl ActionConditions {
    pub fn is_empty(&self) -> bool {
        self.shell.trim().is_empty() && self.bin.is_empty() && self.env.is_empty()
    }

    pub fn bin_requirements(&self) -> Vec<BinRequirement> {
        self.bin.iter().map(BinRequirement::from).collect()
    }

    pub fn env_requirements(&self) -> Vec<EnvRequirement> {
        self.env
            .iter()
            .filter_map(|(key, spec)| env_requirement(key, spec))
            .collect()
    }

    pub fn env_conditions(&self) -> EnvConditions {
        EnvConditions(
            self.env_requirements()
                .into_iter()
                .map(|req| req.condition)
                .collect(),
        )
    }
}

fn env_requirement(key: &str, spec: &EnvConditionSpec) -> Option<EnvRequirement> {
    let condition = spec.condition(key)?;
    let (notes, required) = match spec {
        EnvConditionSpec::Equals(_) => (None, true),
        EnvConditionSpec::Spec(spec) => (spec.notes.clone(), spec.required),
    };
    Some(EnvRequirement {
        condition,
        notes,
        required,
    })
}

// ---------------------------------------------------------------------------
// Registry action manifest (`actions/<id>/action.toml` or third-party raw `.toml`)
// ---------------------------------------------------------------------------

/// Validates a comma-separated shell flavor string (`posix`, `fish`, `powershell`, `cmd`).
fn validate_shell_flavors(label: &str, declared: &str) -> Result<()> {
    for token in declared.split(',').map(str::trim) {
        if token.parse::<ShellFlavor>().is_err() {
            bail!(
                "{label} has invalid shell flavor '{token}' \
                 (allowed: posix, fish, powershell, cmd)"
            );
        }
    }
    Ok(())
}

/// A single sub-action inside a multi-action pack (`[actions.<sub_id>]` in `action.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackSubAction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub desc: String,
    /// Inline shell command, or `@<file>` pointing to a script inside `actions/<pack-id>/`.
    pub cmd: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<HelpSource>,
    #[serde(default, skip_serializing_if = "ActionConditions::is_empty")]
    pub conditions: ActionConditions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionManifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub desc: String,
    /// Free-form notes shown in the install modal and installed-action UI.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Inline shell command, or `@<file>` pointing to the entrypoint inside `actions/<id>/`.
    /// Empty for pack manifests that declare `[actions.<sub_id>]` instead.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cmd: String,
    /// Sub-actions for a multi-action pack (mutually exclusive with top-level `cmd`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<String, PackSubAction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<HelpSource>,
    #[serde(default, skip_serializing_if = "ActionConditions::is_empty")]
    pub conditions: ActionConditions,
}

pub const MAX_DESC_LEN: usize = 40;

fn validate_desc(label: &str, desc: &str) -> Result<()> {
    let trimmed = desc.trim();
    if trimmed.contains('\n') || trimmed.contains('\r') {
        bail!("{label} 'desc' must be a single line");
    }
    if trimmed.ends_with('.') {
        bail!("{label} 'desc' must not end with a period");
    }
    let len = trimmed.chars().count();
    if len > MAX_DESC_LEN {
        bail!("{label} 'desc' is too long ({len} chars, max {MAX_DESC_LEN}): '{trimmed}'");
    }
    Ok(())
}

impl ActionManifest {
    pub fn load(path: &Path) -> Result<Self> {
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", collapse_tilde(path)))?;
        toml::from_str(&contents)
            .with_context(|| format!("failed to parse {}", collapse_tilde(path)))
    }

    pub fn is_pack(&self) -> bool {
        !self.actions.is_empty()
    }

    /// Returns all `@<file>` script entrypoints referenced by this manifest (single or pack).
    pub fn script_entries(&self) -> Vec<&str> {
        if self.is_pack() {
            self.actions
                .values()
                .filter_map(|sub| script_entry(&sub.cmd))
                .collect()
        } else {
            script_entry(&self.cmd).into_iter().collect()
        }
    }

    /// Returns all `@<file>` help files referenced by this manifest (single or pack).
    pub fn help_files(&self) -> Vec<&Path> {
        let mut files = Vec::new();
        if let Some(HelpSource::File(path)) = &self.help {
            files.push(path.as_path());
        }
        for sub in self.actions.values() {
            if let Some(HelpSource::File(path)) = &sub.help {
                files.push(path.as_path());
            }
        }
        files
    }

    fn validate_bin_condition(label: &str, bin: &BinCondition) -> Result<()> {
        if crate::conditions::bin_alternatives(bin.name())
            .next()
            .is_none()
        {
            bail!("{label} has an empty binary name in conditions.bin");
        }
        if let Some(min_version) = bin.min_version() {
            if bin.name().matches('|').count() != min_version.matches('|').count() {
                bail!(
                    "{label} has min_version '{min_version}' with a different number of '|' alternatives than bin '{}'",
                    bin.name()
                );
            }
        }
        Ok(())
    }

    fn validate_help(label: &str, help: &Option<HelpSource>) -> Result<()> {
        if let Some(HelpSource::File(path)) = help {
            let rel = path.to_string_lossy();
            validate_rel_file(&rel)
                .with_context(|| format!("{label} has invalid help file path '@{rel}'"))?;
        }
        Ok(())
    }

    pub fn validate(&self, id: &str) -> Result<()> {
        validate_action_id(id)?;
        validate_desc(&format!("action '{id}'"), &self.desc)?;
        Self::validate_help(&format!("action '{id}'"), &self.help)?;

        let has_cmd = !self.cmd.trim().is_empty();
        let has_actions = !self.actions.is_empty();
        if !has_cmd && !has_actions {
            bail!("action '{id}' must specify either a non-empty 'cmd' or '[actions.<name>]'");
        }
        if has_cmd && has_actions {
            bail!("action '{id}' cannot specify both top-level 'cmd' and '[actions.<name>]'");
        }

        validate_remote_opts(&self.opts)?;

        for tag in &self.tags {
            if !crate::tags::is_plain_tag(tag) {
                bail!("action '{id}' has invalid tag '{tag}' (allowed: a-z, 0-9, '_', '/', '-')");
            }
        }

        if has_actions && !self.conditions.is_empty() {
            bail!(
                "pack '{id}' cannot declare top-level conditions; declare conditions on [actions.<name>]"
            );
        }

        for bin in &self.conditions.bin {
            Self::validate_bin_condition(&format!("action '{id}'"), bin)?;
        }
        Self::validate_env_conditions(&format!("action '{id}'"), &self.conditions)?;

        let top_shell = self.conditions.shell.trim();
        if !top_shell.is_empty() {
            validate_shell_flavors(&format!("action '{id}'"), top_shell)?;
        }

        if has_cmd {
            if let Some(entry) = script_entry(&self.cmd) {
                validate_rel_file(entry)
                    .with_context(|| format!("action '{id}' has invalid @entrypoint"))?;
            }
            return Ok(());
        }

        for (sub_id, sub) in &self.actions {
            validate_subaction_id(sub_id)
                .with_context(|| format!("pack '{id}' has invalid sub-action id '{sub_id}'"))?;
            let label = format!("action '{id}/{sub_id}'");
            validate_desc(&label, &sub.desc)?;
            Self::validate_help(&label, &sub.help)?;

            if sub.cmd.trim().is_empty() {
                bail!("{label} must specify a non-empty 'cmd'");
            }
            let sub_shell = sub.conditions.shell.trim();
            if !sub_shell.is_empty() {
                validate_shell_flavors(&label, sub_shell)?;
            }

            if let Some(entry) = script_entry(&sub.cmd) {
                validate_rel_file(entry)
                    .with_context(|| format!("{label} has invalid @entrypoint"))?;
            }

            let merged_opts: Vec<String> =
                self.opts.iter().chain(sub.opts.iter()).cloned().collect();
            validate_remote_opts(&merged_opts)
                .with_context(|| format!("{label} has invalid or conflicting opts"))?;

            for tag in &sub.tags {
                if !crate::tags::is_plain_tag(tag) {
                    bail!("{label} has invalid tag '{tag}' (allowed: a-z, 0-9, '_', '/', '-')");
                }
            }
            for bin in &sub.conditions.bin {
                Self::validate_bin_condition(&label, bin)?;
            }
            Self::validate_env_conditions(&label, &sub.conditions)?;
        }

        Ok(())
    }

    fn validate_env_conditions(label: &str, conditions: &ActionConditions) -> Result<()> {
        for (key, spec) in &conditions.env {
            if let EnvConditionSpec::Spec(req) = spec {
                match (&req.equals, &req.not_equals) {
                    (Some(_), Some(_)) => {
                        bail!("{label} has both 'equals' and 'not_equals' for conditions.env.{key}")
                    }
                    (None, None) => {
                        bail!("{label} conditions.env.{key} must specify 'equals' or 'not_equals'")
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Generated online index (`index.json`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryIndex {
    pub schema_version: u32,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub tags: Vec<TagSummary>,
    #[serde(default)]
    pub actions: Vec<RegistryAction>,
}

impl RegistryIndex {
    pub fn find_action(&self, id: &str) -> Option<&RegistryAction> {
        self.actions.iter().find(|a| a.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSummary {
    pub id: String,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryActionKind {
    Cmd,
    Script,
    Pack,
}

impl RegistryActionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cmd => "cmd",
            Self::Script => "script",
            Self::Pack => "pack",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryPackMember {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryAction {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub desc: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub kind: RegistryActionKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pack_members: Vec<RegistryPackMember>,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

impl RegistryAction {
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or(&self.id)
    }
}

// ---------------------------------------------------------------------------
// Local installed remote library (`~/.commandshell/remote/manifest.toml`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub actions: BTreeMap<String, InstalledRemoteAction>,
}

fn default_schema_version() -> u32 {
    MANIFEST_SCHEMA_VERSION
}

impl Default for RemoteManifest {
    fn default() -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            actions: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledRemoteAction {
    #[serde(flatten)]
    pub manifest: ActionManifest,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    /// Present only for third-party/unverified URL installs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl std::ops::Deref for InstalledRemoteAction {
    type Target = ActionManifest;

    fn deref(&self) -> &Self::Target {
        &self.manifest
    }
}

impl InstalledRemoteAction {
    pub fn display_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.manifest
            .name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or(id)
    }

    pub fn is_official(&self) -> bool {
        self.source.is_none()
    }

    /// Returns all on-disk script entrypoint paths referenced by this installed entry
    /// (single script or script-backed pack sub-actions).
    pub fn entry_paths(&self, remote_dir: &Path, id: &str) -> Vec<PathBuf> {
        self.manifest
            .script_entries()
            .into_iter()
            .map(|entry| remote_dir.join("actions").join(id).join(entry))
            .collect()
    }

    /// Returns the flat remote action IDs exposed by this installed entry:
    /// `[id]` for a single action, or `["<id>/<sub_id>", ...]` for a pack.
    pub fn flat_action_ids(&self, id: &str) -> Vec<String> {
        if self.manifest.is_pack() {
            self.manifest
                .actions
                .keys()
                .map(|sub_id| format!("{id}/{sub_id}"))
                .collect()
        } else {
            vec![id.to_string()]
        }
    }
}

/// A resolved flat action inside [`RemoteManifest`] — either a standalone action
/// or a `<pack>/<sub_id>` member of an installed pack.
pub struct ResolvedRemoteAction<'a> {
    /// Registry entry ID (pack ID for pack members, or the action ID itself).
    pub entry_id: &'a str,
    pub entry: &'a InstalledRemoteAction,
    /// `Some((sub_id, sub))` when this action comes from a pack.
    pub sub: Option<(&'a str, &'a PackSubAction)>,
}

impl<'a> ResolvedRemoteAction<'a> {
    pub fn cmd(&self) -> &'a str {
        match self.sub {
            Some((_, sub)) => &sub.cmd,
            None => &self.entry.cmd,
        }
    }

    pub fn desc(&self) -> &'a str {
        match self.sub {
            Some((_, sub)) => &sub.desc,
            None => &self.entry.desc,
        }
    }

    pub fn display_name(&self) -> &'a str {
        match self.sub {
            Some((sub_id, sub)) => sub
                .name
                .as_deref()
                .filter(|n| !n.is_empty())
                .unwrap_or(sub_id),
            None => self.entry.display_name(self.entry_id),
        }
    }

    pub fn raw_tags(&self) -> &'a [String] {
        match self.sub {
            Some((_, sub)) if !sub.tags.is_empty() => &sub.tags,
            _ => &self.entry.tags,
        }
    }

    pub fn help(&self) -> Option<&'a HelpSource> {
        match self.sub {
            Some((_, sub)) => sub.help.as_ref().or(self.entry.help.as_ref()),
            None => self.entry.help.as_ref(),
        }
    }

    pub fn opts(&self) -> Vec<&'a str> {
        match self.sub {
            Some((_, sub)) => self
                .entry
                .opts
                .iter()
                .chain(sub.opts.iter())
                .map(|s| s.as_str())
                .collect(),
            None => self.entry.opts.iter().map(|s| s.as_str()).collect(),
        }
    }

    pub fn is_host_compatible(&self) -> bool {
        is_host_compatible_id(self.entry_id)
    }

    pub fn env_conditions(&self) -> EnvConditions {
        match self.sub {
            Some((_, sub)) => sub.conditions.env_conditions(),
            None => self.entry.conditions.env_conditions(),
        }
    }
}

impl RemoteManifest {
    /// Looks up a flat remote action ID (standalone `<id>` or pack member `<pack>/<sub_id>`).
    pub fn resolve_action<'a>(&'a self, flat_id: &str) -> Option<ResolvedRemoteAction<'a>> {
        if let Some((pack_id, sub_id)) = flat_id.split_once('/') {
            let (entry_id, entry) = self.actions.get_key_value(pack_id)?;
            let (key, sub) = entry.actions.get_key_value(sub_id)?;
            return Some(ResolvedRemoteAction {
                entry_id: entry_id.as_str(),
                entry,
                sub: Some((key.as_str(), sub)),
            });
        }
        let (entry_id, entry) = self.actions.get_key_value(flat_id)?;
        if entry.is_pack() {
            return None;
        }
        Some(ResolvedRemoteAction {
            entry_id: entry_id.as_str(),
            entry,
            sub: None,
        })
    }
    /// Loads `<remote_dir>/manifest.toml`, returning an empty manifest if absent.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", collapse_tilde(path)))?;
        toml::from_str(&contents)
            .with_context(|| format!("failed to parse {}", collapse_tilde(path)))
    }

    /// Writes `manifest.toml` atomically.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", collapse_tilde(parent)))?;
        }
        let contents = toml::to_string_pretty(self)
            .with_context(|| format!("failed to serialize {}", collapse_tilde(path)))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, contents)
            .with_context(|| format!("failed to write {}", collapse_tilde(&tmp)))?;
        #[cfg(windows)]
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
            .with_context(|| format!("failed to replace {}", collapse_tilde(path)))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_action_ids_and_remote_opts() {
        assert!(validate_action_id("git-branch-clean").is_ok());
        assert!(validate_action_id("a1").is_ok());
        assert!(validate_action_id("macos.shutdown").is_ok());
        assert!(validate_action_id("windows.a1-b").is_ok());
        assert!(validate_action_id("unix.window-switch").is_ok());
        assert!(validate_action_id(",,ubuntu.id").is_ok());
        assert!(validate_action_id(",x86_64.id").is_ok());
        assert!(validate_action_id("linux,x86_64.id").is_ok());
        assert!(validate_action_id("linux,x86_64,ubuntu.id").is_ok());
        assert!(validate_action_id("macos,a.b").is_ok());
        assert!(validate_action_id("").is_err());
        assert!(validate_action_id("Git-Clean").is_err());
        assert!(validate_action_id("git/clean").is_err());
        assert!(validate_action_id("-leading").is_err());
        assert!(validate_action_id("win.shutdown").is_err());
        assert!(validate_action_id("macos.").is_err());
        assert!(validate_action_id("macos.Foo").is_err());
        assert!(validate_action_id("foo.bar").is_err());
        assert!(validate_action_id(".id").is_err());
        assert!(validate_action_id("linux,x86_64,ubuntu,extra.id").is_err());
        assert!(validate_action_id("linux.X86_64.id").is_err());
        assert!(validate_action_id("linux.x86_64.id").is_err());
        assert!(validate_action_id("..ubuntu.id").is_err());

        assert!(validate_remote_opts(&["prompt".into(), "ka".into(), "RW".into()]).is_ok());
        assert!(validate_remote_opts(&["ka".into(), "bg".into()]).is_err());
        assert!(validate_remote_opts(&["buffer-out".into()]).is_err());
        assert!(validate_remote_opts(&["buffer-in".into()]).is_err());
    }

    #[test]
    fn rejects_remote_tags_carrying_metacharacters() {
        let manifest = |tags: &[&str]| ActionManifest {
            id: None,
            name: None,
            desc: String::new(),
            notes: String::new(),
            version: None,
            authors: Vec::new(),
            license: None,
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            cmd: "git status".into(),
            actions: BTreeMap::new(),
            opts: Vec::new(),
            help: None,
            conditions: ActionConditions {
                shell: "posix".into(),
                ..Default::default()
            },
        };

        assert!(
            manifest(&["git", "v1-2", "keybinds/x"])
                .validate("id")
                .is_ok()
        );
        // remote tags can never inject postprocessor triggers or filter metacharacters
        for tag in ["alias:sudo", "key:^G", "s*", "!slow"] {
            assert!(manifest(&[tag]).validate("id").is_err(), "{tag}");
        }
    }

    #[test]
    fn validates_optional_shell_condition() {
        let manifest = |cmd: &str, shell: &str| ActionManifest {
            id: None,
            name: None,
            desc: String::new(),
            notes: String::new(),
            version: None,
            authors: Vec::new(),
            license: None,
            tags: Vec::new(),
            cmd: cmd.into(),
            actions: BTreeMap::new(),
            opts: Vec::new(),
            help: None,
            conditions: ActionConditions {
                shell: shell.into(),
                ..Default::default()
            },
        };

        assert!(manifest("numr", "").validate("id").is_ok());
        assert!(manifest("numr", "  ").validate("id").is_ok());
        assert!(manifest("@run.sh", "").validate("id").is_ok());
        assert!(manifest("git status", "posix").validate("id").is_ok());
        assert!(manifest("git status", "fish,posix").validate("id").is_ok());
        for bad in ["zsh", "!fish", "*", "posix,"] {
            assert!(manifest("git status", bad).validate("id").is_err(), "{bad}");
        }
    }

    #[test]
    fn validates_env_conditions_require_one_operator() {
        let conditions = |equals: Option<&str>, not_equals: Option<&str>| ActionConditions {
            env: BTreeMap::from([(
                "KEY".into(),
                EnvConditionSpec::Spec(EnvSpec {
                    equals: equals.map(str::to_string),
                    not_equals: not_equals.map(str::to_string),
                    notes: None,
                    required: true,
                }),
            )]),
            ..Default::default()
        };

        assert!(
            ActionManifest::validate_env_conditions("test", &conditions(Some("a"), None)).is_ok()
        );
        assert!(
            ActionManifest::validate_env_conditions("test", &conditions(None, Some("b"))).is_ok()
        );
        assert!(ActionManifest::validate_env_conditions("test", &conditions(None, None)).is_err());
        assert!(
            ActionManifest::validate_env_conditions("test", &conditions(Some("a"), Some("b")))
                .is_err()
        );
    }

    #[test]
    fn validates_bin_min_version_alternatives() {
        let bin = |name: &str, min_version: Option<&str>| {
            BinCondition::Detailed(BinSpec {
                name: name.into(),
                install: None,
                notes: None,
                min_version: min_version.map(str::to_string),
                required: true,
            })
        };

        assert!(
            ActionManifest::validate_bin_condition("test", &bin("bat|cat", Some("1.0|2.0")))
                .is_ok()
        );
        assert!(ActionManifest::validate_bin_condition("test", &bin("bat", Some("1.0"))).is_ok());
        assert!(
            ActionManifest::validate_bin_condition("test", &bin("bat|cat", Some("1.0"))).is_err()
        );
    }

    #[test]
    fn remote_manifest_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.toml");

        let mut manifest = RemoteManifest::default();
        manifest.actions.insert(
            "git-branch-clean".into(),
            InstalledRemoteAction {
                manifest: ActionManifest {
                    id: None,
                    name: Some("clean branches".into()),
                    desc: "Delete merged branches".into(),
                    notes: "Requires a clean working tree.".into(),
                    version: Some("1.0.0".into()),
                    authors: vec!["commandspaceorg".into()],
                    license: Some("MIT".into()),
                    tags: vec!["git".into()],
                    cmd: "git branch -d".into(),
                    actions: BTreeMap::new(),
                    opts: vec!["ka".into()],
                    help: None,
                    conditions: ActionConditions {
                        shell: "posix".into(),
                        bin: vec![
                            BinCondition::Name("git".into()),
                            BinCondition::Detailed(BinSpec {
                                name: "delta".into(),
                                install: Some("cargo install git-delta".into()),
                                notes: Some("Syntax-highlighted diffs".into()),
                                min_version: None,
                                required: false,
                            }),
                        ],
                        env: BTreeMap::from([
                            (
                                "A_TOKEN".into(),
                                EnvConditionSpec::Spec(EnvSpec {
                                    equals: Some("token".into()),
                                    not_equals: None,
                                    notes: Some("API token".into()),
                                    required: false,
                                }),
                            ),
                            (
                                "Z_SESSION".into(),
                                EnvConditionSpec::Equals("wayland".into()),
                            ),
                            (
                                "NO_SLEEP".into(),
                                EnvConditionSpec::Spec(EnvSpec {
                                    equals: None,
                                    not_equals: Some("true".into()),
                                    notes: None,
                                    required: true,
                                }),
                            ),
                        ]),
                        ..Default::default()
                    },
                },
                sha256: sha256_hex(b"git branch -d"),
                source: None,
            },
        );
        manifest.save(&path).unwrap();

        let reloaded = RemoteManifest::load(&path).unwrap();
        assert_eq!(reloaded, manifest);
    }

    #[test]
    fn pack_manifest_validation_and_round_trip() {
        let raw = r#"
name = "linecast"
desc = "Weather, sky, tides, radar, and maps"
version = "0.1.0"
tags = ["weather", "maps"]
opts = ["ka"]

[actions.weather]
desc = "Current conditions"
cmd = "linecast weather"

[actions.weather.conditions]
shell = "posix"
bin = ["linecast"]

[actions.radar]
desc = "Weather radar"
cmd = "linecast radar"
tags = ["radar"]
"#;
        let parsed: ActionManifest = toml::from_str(raw).unwrap();
        assert!(parsed.is_pack());
        assert!(parsed.validate("linecast").is_ok());

        let mut with_outer = parsed.clone();
        with_outer.conditions.shell = "posix".into();
        assert!(with_outer.validate("linecast").is_err());

        let mut both = parsed.clone();
        both.cmd = "linecast weather".into();
        assert!(both.validate("linecast").is_err());

        let mut conflicting = parsed.clone();
        conflicting.actions.get_mut("weather").unwrap().opts = vec!["bg".into()];
        assert!(conflicting.validate("linecast").is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.toml");
        let mut remote = RemoteManifest::default();
        remote.actions.insert(
            "linecast".into(),
            InstalledRemoteAction {
                manifest: parsed,
                sha256: "abc".into(),
                source: None,
            },
        );
        remote.save(&path).unwrap();
        assert_eq!(remote, RemoteManifest::load(&path).unwrap());
    }
}
