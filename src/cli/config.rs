use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;
use std::{path::PathBuf, process};

use cba::bath::collapse_tilde;
use cba::bs::create_dir;
use indexmap::IndexMap;

use super::serde::Program;
use super::{BINARY_FULL, paths};
use crate::errors::ConfigError;
use crate::execute::keepalive::KeepaliveCondition;
use crate::shell::{Dialect, Shell, ShellKind};

// -- CONSTANTS
pub const VIEW_FILENAME: &str = "commandshell.toml";
pub const REMOTE_MANIFEST_FILENAME: &str = "manifest.toml";
pub const REMOTE_VIEW_ID: &str = "remote";

pub const RESERVED_VIEW_NAMES: &[&str] = &["actions", "views", "themes", REMOTE_VIEW_ID];

pub fn is_reserved_view_name(name: &str) -> bool {
    RESERVED_VIEW_NAMES.contains(&name)
}

pub const AUTO_TEMPLATE_SHEBANG_SUFFIXES: &[&str] = &["/zsh", "/bash"];

/// Bundled `commandshell.toml` copied into a missing `<local_dir>/main` view.
pub const BUNDLED_MAIN_VIEW: &str = include_str!("../../assets/config/main.toml");

// -- CONFIG
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// local views from here
    pub local_dir: PathBuf,

    /// remote views from here
    pub remote_dir: PathBuf,

    /// store symlinks, templated files and previews
    pub data_dir: PathBuf,

    /// cache
    pub cache_dir: PathBuf,

    /// directory for storing history and other state.
    pub state_dir: PathBuf,

    /// URL of the online action registry index (`index.json`).
    pub registry_url: String,

    /// Shell to run actions in and generate artifacts for: a kind, or a kind
    /// pinned to an executable (`$SHELL` when unset).
    pub default_shell: Option<Shell>,

    pub compile: CompileConfig,
    pub apply: ApplyConfig,
    pub execute: ExecuteConfig,
    pub pager: PagerConfig,
    pub run: RunConfig,

    /// Shell postprocessors keyed by their tag trigger, in declaration order.
    pub postprocessors: PostprocessorMap,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

pub const REGISTRY_URL_ENV: &str = "COMMANDSHELL_REGISTRY_URL";

/// Initialize the process-wide configuration; the first call wins.
pub fn init(mut cfg: Config) {
    cfg.apply_env_overrides();
    let _ = CONFIG.set(cfg);
}

/// The process-wide configuration, [`Config::default`] when [`init`] was never
/// called (library and unit-test use).
pub fn cfg() -> &'static Config {
    CONFIG.get_or_init(Config::default)
}

impl Default for Config {
    fn default() -> Self {
        let bundled = BundledDefaults::load();
        Self {
            local_dir: paths::local_dir(),
            remote_dir: paths::remote_dir(),
            data_dir: paths::state_dir().to_path_buf(),
            cache_dir: paths::cache_dir().to_path_buf(),
            state_dir: paths::state_dir().to_path_buf(),
            registry_url: crate::remote::manifest::official_registry_index_url(),
            default_shell: None,

            compile: Default::default(),
            execute: bundled.execute,
            apply: Default::default(),
            pager: Default::default(),
            run: bundled.run,
            postprocessors: bundled.postprocessors,
        }
    }
}

impl Config {
    /// Parses and validates a `config.toml` document.
    pub fn parse(contents: &str) -> Result<Config, ConfigError> {
        let cfg: Config = toml::from_str(contents).map_err(ConfigError::Toml)?;
        crate::rewrite::validate_postprocessors(&cfg.postprocessors)?;
        Ok(cfg)
    }

    pub fn apply_env_overrides(&mut self) {
        if let Ok(url) = std::env::var(REGISTRY_URL_ENV) {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                self.registry_url = trimmed.to_string();
            }
        }
    }

    pub fn log_path(&self) -> PathBuf {
        if cfg!(debug_assertions) {
            self.state_dir.join(format!("{BINARY_FULL}.dev.log"))
        } else {
            self.state_dir.join(format!("{BINARY_FULL}.log"))
        }
    }

    /// The compiled views for `kind` (`<cache_dir>/views.<kind>`).
    pub fn views_cache_path_for(&self, kind: ShellKind) -> PathBuf {
        self.cache_dir.join(format!("views.{kind}"))
    }

    /// The compiled views for `dialect` (`<cache_dir>/views.<d>`).
    pub fn views_cache_path(&self, dialect: Dialect) -> PathBuf {
        self.views_cache_path_for(dialect.shell())
    }

    /// Where all the final binaries are collected (added to `$PATH`).
    pub fn link_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
    }

    /// Where unexposed remote scripts live (executed by absolute path, not on `$PATH`).
    pub fn libexec_dir(&self) -> PathBuf {
        self.data_dir.join("libexec")
    }

    /// The user's main view config (`<local_dir>/main/commandshell.toml`).
    pub fn main_config_path(&self) -> PathBuf {
        self.local_dir.join("main").join(VIEW_FILENAME)
    }

    /// Seed the main view from the bundled template when it does not exist yet.
    /// Returns whether a new file was written.
    pub fn ensure_main_view(&self) -> std::io::Result<bool> {
        let path = self.main_config_path();
        if path.is_file() {
            return Ok(false);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, BUNDLED_MAIN_VIEW)?;
        Ok(true)
    }

    /// The installed remote actions manifest (`<remote_dir>/manifest.toml`).
    pub fn remote_manifest_path(&self) -> PathBuf {
        self.remote_dir.join(REMOTE_MANIFEST_FILENAME)
    }

    /// Directory where downloaded remote scripts are stored (`<remote_dir>/actions`).
    pub fn remote_actions_dir(&self) -> PathBuf {
        self.remote_dir.join("actions")
    }

    /// Cached online registry index (`<cache_dir>/registry-index.json`).
    pub fn registry_cache_path(&self) -> PathBuf {
        self.cache_dir.join("registry-index.json")
    }

    /// Cached HTTP ETag for the registry index (`<cache_dir>/registry-index.etag`).
    pub fn registry_etag_path(&self) -> PathBuf {
        self.cache_dir.join("registry-index.etag")
    }

    /// The join of the source files emitted for `dialect` (`<data_dir>/source.<d>`).
    pub fn generated_source(&self, dialect: Dialect) -> PathBuf {
        self.data_dir.join(format!("source.{dialect}"))
    }

    pub fn check_dirs_or_exit(&self) {
        let dirs = [
            &self.local_dir,
            &self.remote_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.state_dir,
        ];

        for dir in dirs {
            if !create_dir(dir) {
                process::exit(1)
            }
        }
    }

    pub fn rewrite_path(&self, path: &Path) -> String {
        if self.apply.log_full_paths {
            return path.to_string_lossy().to_string();
        }
        if let Some(abbreviated) = crate::run::globals::GLOBAL::get_misc().abbreviate(
            path,
            &self.local_dir,
            &self.remote_dir,
        ) {
            return abbreviated;
        }

        if let Ok(rest) = path.strip_prefix(self.link_dir()) {
            let mut p = PathBuf::from("*");
            if !rest.as_os_str().is_empty() {
                p.push(rest);
            }
            p.to_string_lossy().to_string()
        } else {
            collapse_tilde(path)
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompileConfig {
    pub auto_alias: bool,
    pub skip_after_hash: bool,
    // pub aa_max_length: usize,

    // pub separator: String,
    // output-separator?
}
impl Default for CompileConfig {
    fn default() -> Self {
        Self {
            auto_alias: false,
            skip_after_hash: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ApplyConfig {
    pub resolve_bin_paths: bool,
    pub log_full_paths: bool,
}

impl Default for ApplyConfig {
    fn default() -> Self {
        Self {
            resolve_bin_paths: true,
            log_full_paths: false,
        }
    }
}

// -- RUN

/// Launcher defaults (`[run]` section).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunConfig {
    /// Tag filter applied by `run` when `--tags` is omitted.
    ///
    /// Passing any `--tags` replaces it completely.
    pub default_tags: Vec<String>,
    /// Return to the picker instead of quitting while background tasks run.
    pub no_quit_with_background_tasks: bool,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            default_tags: vec!["!key:*".into()],
            no_quit_with_background_tasks: true,
        }
    }
}

impl RunConfig {
    /// The tag patterns `run` filters with: any explicit `tags` replace `default_tags`.
    pub fn patterns<'a>(&'a self, tags: &'a [String]) -> &'a [String] {
        if tags.is_empty() {
            &self.default_tags
        } else {
            tags
        }
    }
}

// -- POSTPROCESSORS

/// Shell postprocessors keyed by their primary tag trigger.
pub type PostprocessorMap = IndexMap<String, PostprocessorConfig>;

/// The postprocessors shipped in `assets/config/config.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BundledDefaults {
    run: RunConfig,
    execute: ExecuteConfig,
    postprocessors: PostprocessorMap,
}

impl BundledDefaults {
    fn load() -> Self {
        toml::from_str(include_str!("../../assets/config/config.toml"))
            .expect("bundled config.toml must deserialize")
    }
}

/// A single template expansion: literal text and `{marker[:q]}` placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum TemplateRule {
    Simple(String),
    Detailed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        once: Option<String>,
        each: String,
    },
}

impl TemplateRule {
    /// The template emitted once per action (before `each`), if any.
    pub fn once(&self) -> Option<&str> {
        match self {
            TemplateRule::Simple(_) => None,
            TemplateRule::Detailed { once, .. } => once.as_deref(),
        }
    }

    /// The template emitted once per matching tag value.
    pub fn each(&self) -> &str {
        match self {
            TemplateRule::Simple(template) => template,
            TemplateRule::Detailed { each, .. } => each,
        }
    }
}

/// One template or an ordered list of candidate templates.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum RuleList {
    One(TemplateRule),
    Many(Vec<TemplateRule>),
}

impl RuleList {
    /// The candidate rules, in the order they are tried.
    pub fn rules(&self) -> &[TemplateRule] {
        match self {
            RuleList::One(rule) => std::slice::from_ref(rule),
            RuleList::Many(rules) => rules,
        }
    }
}

/// A declared shell postprocessor (`[postprocessors.<name>]`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostprocessorConfig {
    /// Short/alternate tag triggers that canonicalize to this processor's key (e.g. `["a"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Value introduces a shell command/alias name: participates in `Views::check_collisions`.
    pub claims_name: bool,
    pub zsh: Option<RuleList>,
    pub bash: Option<RuleList>,
    pub fish: Option<RuleList>,
    pub posix: Option<RuleList>,
}

impl PostprocessorConfig {
    /// The rules for `dialect`, `None` when this processor emits nothing there.
    pub fn rules_for(&self, dialect: Dialect) -> Option<&RuleList> {
        match dialect {
            Dialect::Zsh => self.zsh.as_ref(),
            Dialect::Bash => self.bash.as_ref(),
            Dialect::Fish => self.fish.as_ref(),
            Dialect::Posix => self.posix.as_ref(),
        }
    }
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExecuteConfig {
    /// Ordinarily, commands are either a program path, or a string passed to the default shell to be executed, depending on the type.
    /// Setting this passes those commands to this program (as a single argument) instead.
    pub spawn_with: Option<Program>,
    /// This program is used to run programs in the background (see `spawn_with`).
    pub spawn_bg_with: Option<Program>,

    /// By default, for supported shells, complex commands are run using a non-interactive shell with the commandshell source files loaded. The source files are loaded either using arguments, environment variables, or by a command prefix, depending on the shell.
    /// Specifying shell_args or shell_prefix overrides the default loading mechanism.
    pub shell_args: Option<Vec<String>>,

    /// By default, for supported shells, complex commands are run using a non-interactive shell with the commandshell source files loaded. The source files are loaded either using arguments, environment variables, or by a command prefix, depending on the shell.
    /// Specifying shell_args or shell_prefix overrides the default loading mechanism.
    pub shell_prefix: Option<Vec<String>>,

    /// Any additional environment variables to set when running commands.
    pub envs: Vec<(String, String)>,

    /// Run shell commands in an interactive shell so user shell initialization scripts
    /// (e.g. `.zshrc`, `.bashrc`) are sourced.
    pub interactive_shell: bool,

    /// Pause for confirmation after a foreground `Normal` command whose outcome
    /// matches this expression; an empty string disables it.
    pub auto_keepalive: KeepaliveCondition,
}

/// Knobs for the help pager (`[pager]` section).
#[derive(Debug, Default, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PagerConfig {
    /// Show line numbers in the pager.
    pub line_numbers: bool,
    /// Footer prompt text shown by the pager.
    pub prompt: Option<String>,
    /// Always enable horizontal scrolling (Ctrl+h still toggles it).
    pub horizontal_scroll: bool,
    /// Enable horizontal mouse wheel scrolling (`scroll:left` / `scroll:right`).
    pub mouse_horizontal_scroll: bool,
    /// Queries with no uppercase chars match case-insensitively; queries with
    /// uppercase remain case-sensitive.
    pub smart_case: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_default_config_parses_and_validates() {
        let cfg = Config::parse(include_str!("../../assets/config/config.toml")).unwrap();

        let alias = &cfg.postprocessors["alias"];
        assert!(alias.claims_name);
        assert_eq!(alias.aliases, ["a"]);
        assert_eq!(
            alias.zsh.as_ref().unwrap().rules().len(),
            3,
            "alias falls back over {{fn}}, {{bin}}, and {{cmd}}"
        );
        assert!(cfg.postprocessors["key"].zsh.is_some());
    }

    #[test]
    fn run_default_tags_apply_only_without_explicit_tags() {
        let cfg = Config::default();
        let filter = |tags: &[String]| {
            crate::tags::build_filter(cfg.run.patterns(tags), &cfg.postprocessors)
        };

        assert!(!filter(&[]).matches_all(&["key:^G".to_string()]));
        assert!(filter(&[]).matches_all(&["git".to_string()]));

        // any explicit `--tags` drops `default_tags` completely
        let explicit = ["git".to_string()];
        assert!(filter(&explicit).matches_all(&["git".to_string(), "key:^G".to_string()]));
        assert!(!filter(&explicit).matches_all(&["slow".to_string()]));
    }

    #[test]
    fn ensure_main_view_seeds_bundled_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.local_dir = dir.path().join("local");

        assert!(cfg.ensure_main_view().unwrap());
        let path = cfg.main_config_path();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), BUNDLED_MAIN_VIEW);

        std::fs::write(&path, "existing").unwrap();
        assert!(!cfg.ensure_main_view().unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "existing");
    }

    #[test]
    fn rejects_unknown_template_markers() {
        let err =
            Config::parse("[postprocessors.sudo]\nclaims_name = false\nzsh = \"sudo {typo}\"\n")
                .unwrap_err();

        assert!(err.to_string().contains("{typo}"), "{err}");
    }
}
