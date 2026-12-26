use std::fs::OpenOptions;
use std::path::PathBuf;

use clap::Parser;

use cba::_dbg;
use cba::bait::ResultExt;
use cba::bo::load_type_or_default;
use cba::bog::{self, BogOkExt};
use commandshell::cli::clap::Cli;
use commandshell::cli::config::{self, Config, cfg};
use commandshell::cli::handlers::*;

pub use log::LevelFilter;

fn main() {
    let cli = Cli::parse();

    bog::init_bogger(true, true);

    let mut loaded: Config =
        load_type_or_default(commandshell::cli::paths::config_path(), None, Config::parse);
    loaded.default_shell =
        commandshell::shell::resolve(cli.cli_opts.shell, loaded.default_shell.take());
    log::debug!("{loaded:?}");

    config::init(loaded);
    commandshell::run::mm_config::init_misc(&commandshell::cli::paths::mm_cfg_path());

    cfg().check_dirs_or_exit();
    cfg().ensure_main_view().__ebog();

    #[cfg(debug_assertions)]
    let verbosity = 6;
    #[cfg(not(debug_assertions))]
    let verbosity = cli.cli_opts.verbosity();
    init_logger(verbosity, cfg().log_path(), false);

    _dbg!(&cli; cfg());
    _dbg!(handle_subcommand(cli)).__ebog();
}

fn init_logger(verbosity: u8, log_path: PathBuf, append: bool) {
    bog::init_bogger(true, true);
    bog::init_filter(verbosity);

    let mut builder = env_logger::Builder::from_default_env();
    use commandshell::cli::BINARY_FULL;

    #[cfg(debug_assertions)]
    {
        builder
            .filter(None, log::LevelFilter::Info)
            .filter(Some("nucleo"), log::LevelFilter::Trace)
            .filter(Some("cba"), log::LevelFilter::Trace)
            .filter(Some("matchmaker"), log::LevelFilter::Trace)
            .filter(Some(BINARY_FULL), log::LevelFilter::Trace);
    }
    #[cfg(not(debug_assertions))]
    {
        builder
            .format_module_path(false)
            .format_target(false)
            .format_timestamp(None);

        let level = cba::bother::level_filter::from_env();

        builder
            .filter(Some("matchmaker"), level)
            .filter(Some(BINARY_FULL), level);
    }

    let mut opts = OpenOptions::new();

    opts.create(true);
    if append {
        opts.append(true);
    } else {
        opts.truncate(true).write(true);
    }

    if let Some(log_file) = opts
        .open(log_path)
        .prefix("Failed to open log file")
        ._wbog()
    {
        builder.target(env_logger::Target::Pipe(Box::new(log_file)));
    }

    builder.init();
}
