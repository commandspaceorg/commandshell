//! Building the shell invocation that runs an action.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use super::{Dialect, SHELL_ENV, ShellCmd};

/// The current `PATH` with `bins_path` prepended.
fn path_with_bins(bins_path: &Path) -> OsString {
    let current = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(bins_path.to_path_buf()).chain(std::env::split_paths(&current));
    std::env::join_paths(paths).unwrap_or_else(|_| bins_path.as_os_str().to_owned())
}

/// Build the [`Command`] that runs `command` in `shell`, with `bins_path`
/// prepended to `PATH`.
///
/// `init_file` is loaded first so the functions and aliases the generated
/// source defines resolve: POSIX-family shells dot-source it and `eval` the
/// command (aliases only expand at parse time), fish `source`s it. A missing
/// artifact (e.g. nothing scanned for this dialect yet) is skipped, since
/// dot-sourcing it aborts POSIX shells before the command runs. Without an
/// init file the command runs as given. `shell.path` is exported as
/// `COMMANDSHELL_SHELL`.
pub fn build_shell_command(
    shell: &ShellCmd,
    init_file: Option<&Path>,
    bins_path: &Path,
    command: &str,
    interactive: bool,
) -> Command {
    let init_file = init_file.filter(|p| p.is_file());
    let dialect = shell.kind.dialect();

    let mut cmd = Command::new(&shell.path);
    cmd.env(SHELL_ENV, &shell.path);
    // Only dialect shells get an interactive shell: the reason to run one is
    // loading the user's own init files, which dialect-less shells do not have
    // a generated counterpart for.
    if interactive && dialect.is_some() {
        cmd.arg("-i");
    }
    if dialect == Some(Dialect::Bash) {
        cmd.args(["-O", "expand_aliases"]);
    }
    cmd.env("PATH", path_with_bins(bins_path));

    let body = match (dialect, init_file) {
        (Some(Dialect::Fish), Some(init)) => {
            format!("source \"{}\"; {command}", init.to_string_lossy())
        }
        (Some(dialect), Some(init)) => format!(
            ". {}; eval {}",
            dialect.quote(&init.to_string_lossy()),
            dialect.quote(command)
        ),
        _ => command.to_string(),
    };

    cmd.arg(shell.kind.arg()).arg(body);

    cmd
}
