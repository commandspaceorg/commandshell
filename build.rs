use std::{env, path::PathBuf};

use clap::CommandFactory;
use clap_complete::{Shell, generate_to};

// `Dialect` is only needed for its clap `ValueEnum` here.
#[path = "src/shell/dialect.rs"]
#[allow(dead_code)]
mod shell;

mod cli {
    #![allow(dead_code)]

    include!("src/cli/clap.rs");
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/cli/clap.rs");
    println!("cargo::rerun-if-changed=src/shell/dialect.rs");
    println!("cargo::rerun-if-env-changed=SKIP_COMPLETIONS");

    if env::var_os("SKIP_COMPLETIONS").is_some() {
        return;
    }

    let out_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("completions");
    std::fs::create_dir_all(&out_dir).unwrap();

    let mut cmd = cli::Cli::command();
    for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell] {
        generate_to(shell, &mut cmd, cli::BINARY_SHORT, &out_dir).unwrap();
    }
}
