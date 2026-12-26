use std::path::PathBuf;

use clap::{ArgAction, Parser, Subcommand};

use crate::shell::Dialect;

pub static BINARY_FULL: &str = "commandshell";
pub static BINARY_SHORT: &str = "commandshell";

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
#[command(disable_help_subcommand = true)]
pub struct Cli {
    #[command(subcommand)]
    pub subcommand: SubCmd,
    #[command(flatten)]
    pub cli_opts: CliOpts,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct CliOpts {
    #[arg(short, global = true, action = ArgAction::Count)]
    pub verbose: u8,
    #[arg(short, global = true, action = ArgAction::Count)]
    pub quiet: u8,
    /// Shell to generate artifacts for and run actions in (defaults to
    /// `default_shell`, then `$SHELL`).
    #[arg(long, global = true, value_name = "SHELL")]
    pub shell: Option<Dialect>,
}

impl CliOpts {
    pub fn verbosity(&self) -> u8 {
        (4 + self.verbose).saturating_sub(self.quiet)
    }
}

#[derive(Subcommand, Debug)]
pub enum SubCmd {
    /// Scan views and apply the resulting configuration.
    #[command(aliases =  ["b"])]
    Build(BuildArgs),

    /// Launch a view (select from actions).
    #[command(aliases =  ["r"])]
    Run(RunArgs),

    /// Source this for shell initialization
    Init,

    /// Display the currently compiled configuration.
    List(ListArgs),

    /// Download a remote action by catalog ID
    #[command(aliases =  ["d"])]
    Download(DownloadArgs),

    /// Browse or refresh the official action registry catalog
    Registry(RegistryArgs),

    /// Remove an installed remote action
    Remove(RemoveArgs),

    /// Update one or all installed remote actions
    Update(UpdateArgs),

    /// Check an action manifest for publishing
    #[command(aliases =  ["p"])]
    Publish(PublishArgs),

    /// Check host compatibility and dependencies for installed remote actions
    Doctor(DoctorArgs),

    /// Inspect or dump the current configuration
    #[command(aliases =  ["c"])]
    Config(ConfigArgs),
}

#[derive(Debug, Parser, Default, Clone)]
pub struct ListArgs {
    #[arg(long)]
    pub local: bool,
    #[arg(long)]
    pub remote: bool,
    /// Print the installed views as JSON.
    #[arg(long)]
    pub json: bool,
    /// Include hidden/private views and actions.
    #[arg(long)]
    pub all: bool,
    /// Only list actions carrying a matching tag.
    #[arg(long, value_name = "TAGS", value_delimiter = ',')]
    pub tags: Vec<String>,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct RunArgs {
    #[arg(short, long)]
    pub rescan: bool,
    /// View to open (`actions`, `views`, and `themes` are special).
    #[arg(value_name = "VIEW")]
    pub view: String,
    /// Print the selected action instead of running it.
    #[arg(long)]
    pub print: bool,
    /// Include hidden/private views and actions.
    #[arg(long)]
    pub all: bool,
    /// Only show actions carrying a matching tag (replaces `[run] default_tags`).
    #[arg(long, value_name = "TAGS", value_delimiter = ',')]
    pub tags: Vec<String>,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct DownloadArgs {
    /// Catalog action ID (e.g. `git-branch-clean`).
    #[arg(name = "id")]
    pub from: String,
    /// Print the action check report as JSON without installing.
    #[arg(long)]
    pub json: bool,
    /// Install without prompting (warns on unmet conditions or missing dependencies).
    #[arg(short = 'y', long)]
    pub yes: bool,
    /// Bypass the local registry cache when resolving a catalog ID.
    #[arg(long)]
    pub refresh: bool,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct RegistryArgs {
    /// Only list catalog actions carrying a matching tag.
    #[arg(long, value_name = "TAGS", value_delimiter = ',')]
    pub tags: Vec<String>,
    /// Bypass ETag cache and re-fetch `index.json`.
    #[arg(long)]
    pub refresh: bool,
    /// Include actions whose host conditions do not match this machine.
    #[arg(long)]
    pub all: bool,
    /// Print the catalog index as JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct RemoveArgs {
    /// Installed remote action ID to remove.
    pub id: String,
    /// Remove dangling `[[include]] view = "remote"` references from local view configs.
    #[arg(long)]
    pub prune: bool,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct UpdateArgs {
    /// Specific remote action ID to update (updates all official actions if omitted).
    pub id: Option<String>,
    /// Apply updates without prompting.
    #[arg(short = 'y', long)]
    pub yes: bool,
    /// Bypass ETag cache when fetching the catalog.
    #[arg(long)]
    pub refresh: bool,
    /// Remove dangling `[[include]] view = "remote"` references to missing actions from local view configs.
    #[arg(long)]
    pub prune: bool,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct PublishArgs {
    /// Path to an action folder or `action.toml` file.
    #[arg(default_value = ".")]
    pub path: PathBuf,
    /// Open a pull request against commandspaceorg/actions after validation.
    #[arg(long)]
    pub pr: bool,
    /// Bypass ETag cache and fetch the live registry index for version comparison.
    #[arg(long)]
    pub refresh: bool,
    /// Baseline `action.toml`, action folder, actions root, or `index.json` to check against; may be repeated.
    #[arg(long, value_name = "PATH")]
    pub against: Vec<PathBuf>,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct BuildArgs {
    /// Scan and write the compiled cache without applying it.
    #[arg(long, conflicts_with = "no_scan")]
    pub no_apply: bool,
    /// Apply the existing compiled cache without rescanning.
    #[arg(long)]
    pub no_scan: bool,
    /// Preview generated output without writing files.
    #[arg(long)]
    pub dry: bool,
    /// Persist resolved environment values into the cache.
    #[arg(long)]
    pub save_envs: bool,
    /// Allow duplicate action declarations (last one wins) instead of erroring.
    #[arg(long)]
    pub allow_overrides: bool,
    /// Additional path to scan for views (a view dir or directory tree); may be repeated.
    #[arg(short = 'm', long = "view", alias = "module", value_name = "PATH")]
    pub views: Vec<PathBuf>,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct DoctorArgs {
    /// Print the diagnostic report as JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub cmd: Option<ConfigCmd>,
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigCmd {
    /// Show resolved configuration paths.
    Paths(ConfigPathArgs),
    /// Write missing default config files (TTY) or print resolved config.toml (piped).
    Dump,
}

#[derive(Debug, Parser, Default, Clone)]
pub struct ConfigPathArgs {
    /// Print the resolved configuration paths and defaults as JSON.
    #[arg(long)]
    pub json: bool,
}
