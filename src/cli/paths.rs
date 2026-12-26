use cba::{
    birs,
    bog::{BogOkExt, BogUnwrapExt},
    expr_as_path_fn,
};
use std::{env::current_dir, ffi::OsString, path::PathBuf};

use super::BINARY_FULL;

fn env_var_name(suffix: &str) -> String {
    format!(
        "{}_{}",
        BINARY_FULL.to_uppercase().replace('-', "_"),
        suffix
    )
}

/// Environment variable honored by `cba::birs` to override the config directory.
pub fn config_dir_env_var() -> String {
    env_var_name("CONFIG_DIR")
}

/// Environment variable honored by `cba::birs` to override the cache directory.
pub fn cache_dir_env_var() -> String {
    env_var_name("CACHE_DIR")
}

/// Environment variable honored by `cba::birs` to override the state directory.
pub fn state_dir_env_var() -> String {
    env_var_name("STATE_DIR")
}

// ---------------------- DIRS ----------------------
expr_as_path_fn!(
    cache_dir,
    birs::cache_dir(BINARY_FULL)._ebog("Failed to determine cache directory")
);

pub fn local_dir() -> PathBuf {
    __home().join(format!(".{BINARY_FULL}")).join("local")
}

pub fn remote_dir() -> PathBuf {
    __home().join(format!(".{BINARY_FULL}")).join("remote")
}

expr_as_path_fn!(
    state_dir,
    birs::state_dir(BINARY_FULL)._ebog("Failed to determine state directory")
);

// --------------------------------
expr_as_path_fn!(
    config_dir,
    birs::config_dir(BINARY_FULL)._ebog("Failed to determine config directory")
);

pub fn aliases_path() -> PathBuf {
    config_dir().join("aliases.toml")
}

pub fn themes_dir() -> PathBuf {
    config_dir().join("themes")
}

pub fn theme_path() -> PathBuf {
    config_dir().join("theme.toml")
}

pub fn current_exe() -> std::ffi::OsString {
    std::env::current_exe()
        .map(OsString::from)
        .unwrap_or(BINARY_FULL.into())
}

// the absolute current directory AT INITIALIZATION
expr_as_path_fn!(__cwd, current_dir().__ebog());

// the absolute home directory, or root
expr_as_path_fn!(
    __home,
    birs::home_dir()._ebog("Failed to determine home directory")
);

// ---------------------- FILES ----------------------
#[cfg(debug_assertions)]
expr_as_path_fn!(mm_cfg_path, config_dir().join("mm.dev.toml"));
#[cfg(not(debug_assertions))]
expr_as_path_fn!(mm_cfg_path, config_dir().join("mm.toml"));

#[cfg(debug_assertions)]
expr_as_path_fn!(config_path, config_dir().join("dev.toml"));
#[cfg(not(debug_assertions))]
expr_as_path_fn!(config_path, config_dir().join("config.toml"));
