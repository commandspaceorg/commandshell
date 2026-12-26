mod capture;
pub mod keepalive;
mod spawn;

use std::{
    borrow::Cow,
    collections::HashMap,
    path::Path,
    process::{Command, Stdio, exit},
    time::Instant,
};

use cba::{
    _dbg,
    bog::BogOkExt,
    broc::{ChildExt, CommandExt},
    ebog,
};

use crate::{
    cli::{
        config::{Config, cfg},
        serde::Program,
    },
    compile::{
        actions::{StoredPath, Variant},
        opts::{ExecMode, RunOpts},
    },
    execute::keepalive::{KeepaliveCondition, RunOutcome},
    shell::{SHELL_ENV, build_shell_command, resolved},
    utils::prompt::{AfterRun, prompt_enter},
    view::{Cmd, RunView},
};

/// Interactive arguments collected by the input bar for
/// [`RunOpts::prompt`](crate::compile::opts::RunOpts::prompt) actions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PromptArgs {
    #[default]
    Empty,
    Literal(String),
    RawShell(String),
}

pub struct ExitCmd {
    pub view: RunView,
    pub name: String,
    pub cmd: Cmd,
    pub args: PromptArgs,
}

impl std::ops::Deref for ExitCmd {
    type Target = Cmd;
    fn deref(&self) -> &Self::Target {
        &self.cmd
    }
}

impl std::ops::DerefMut for ExitCmd {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.cmd
    }
}

impl ExitCmd {
    /// Dump the selected action for humans instead of executing it (`run --print`).
    pub fn print_dump(&self) {
        let opts = if self.run.is_empty() {
            "none".to_string()
        } else {
            self.run.join_names_long()
        };

        println!("{:<8} {}", "view:", self.view.id);
        println!("{:<8} {}", "action:", self.name);
        println!("{:<8} {}", "variant:", self.variant);
        println!("{:<8} {opts}", "opts:");
        if !self.cmd.tags.is_empty() {
            println!("{:<8} {}", "tags:", self.cmd.tags.join(", "));
        }
        println!("{:<8} {}", "command:", self.resolve());
    }

    /// Execute the command
    pub fn execute(&self) -> anyhow::Result<()> {
        run_command(&self.resolve(), &self.run, &self.args, &self.view.envs)
    }

    /// Execute the command in the current process, returning its exit code
    /// instead of replacing or exiting the process.
    pub fn run_in_process(&self) -> i32 {
        run_command_in_process(
            &self.resolve(),
            &self.run,
            &self.args,
            &self.view.envs,
            AfterRun::Return,
        )
    }

    /// Build the command for asynchronous background execution in the picker:
    /// stdin is `/dev/null` and stdout/stderr are piped for capture.
    pub fn build_bg_command(&self) -> anyhow::Result<Command> {
        let mut cmd = build_command(&self.resolve(), &self.args, &self.view.envs, cfg(), true)?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(cmd)
    }

    /// Build a detached command with all stdio connected to `/dev/null`.
    pub fn build_detached_command(&self) -> anyhow::Result<Command> {
        let mut cmd = build_command(&self.resolve(), &self.args, &self.view.envs, cfg(), true)?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.detach();
        Ok(cmd)
    }

    /// Resolve the action to the program path or shell command string it runs.
    fn resolve(&self) -> Resolved<'_> {
        match &self.variant {
            _ if matches!(self.source, StoredPath::Bin(_)) => {
                Resolved::Program(self.cmd.bin_path(&self.name, &self.view))
            }
            Variant::Alias(x) | Variant::Cmd(x) => Resolved::Shell(Cow::Borrowed(x)),
            Variant::None => Resolved::Shell(Cow::Owned(self.cmd.bin_name(&self.name, &self.view))),
            Variant::Skip => unreachable!(),
        }
    }
}

/// An action resolved to either a program to run or a shell command string.
#[derive(Debug)]
enum Resolved<'a> {
    Program(Cow<'a, Path>),
    Shell(Cow<'a, str>),
}

impl std::fmt::Display for Resolved<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Resolved::Program(path) => write!(f, "{}", path.display()),
            Resolved::Shell(command) => f.write_str(command),
        }
    }
}

/// Append interactively collected arguments to a shell command string.
fn append_shell_args(command: &str, args: &PromptArgs) -> anyhow::Result<String> {
    match args {
        PromptArgs::Empty => Ok(command.to_string()),
        PromptArgs::Literal(s) => {
            let quoted = shlex::try_quote(s)
                .map_err(|e| anyhow::anyhow!("failed to quote shell argument: {e}"))?;
            Ok(format!("{command} {quoted}"))
        }
        PromptArgs::RawShell(s) => Ok(format!("{command} {s}")),
    }
}

fn quote(s: &str) -> anyhow::Result<String> {
    shlex::try_quote(s)
        .map(|q| q.into_owned())
        .map_err(|e| anyhow::anyhow!("failed to quote shell argument: {e}"))
}

fn auto_keepalive_condition(run: &RunOpts) -> Option<&'static KeepaliveCondition> {
    if run.exec_mode != ExecMode::Normal {
        return None;
    }
    let condition = &cfg().execute.auto_keepalive;
    condition.enabled().then_some(condition)
}

fn run_command(
    command: &Resolved<'_>,
    run: &RunOpts,
    user_args: &PromptArgs,
    envs: &HashMap<String, String>,
) -> ! {
    let _ = _dbg!(command);

    let bg = run.is_background();
    let keepalive = run.should_keepalive();
    let auto_keepalive = auto_keepalive_condition(run).is_some();

    if !bg && !keepalive && !auto_keepalive {
        build_execution_command(command, run, user_args, envs, cfg())
            .__ebog()
            ._exec()
    }

    exit(run_command_in_process(
        command,
        run,
        user_args,
        envs,
        AfterRun::Complete,
    ))
}

/// Run a command without leaving the current process, returning its exit code.
fn run_command_in_process(
    command: &Resolved<'_>,
    run: &RunOpts,
    user_args: &PromptArgs,
    envs: &HashMap<String, String>,
    after: AfterRun,
) -> i32 {
    let bg = run.is_background();
    let explicit_keepalive = run.should_keepalive();
    let auto_condition = auto_keepalive_condition(run);

    let mut cmd = match build_execution_command(command, run, user_args, envs, cfg()) {
        Ok(cmd) => cmd,
        Err(e) => {
            ebog!("{e}");
            if explicit_keepalive {
                prompt_enter(after);
            }
            return 1;
        }
    };

    if let Some(condition) = auto_condition {
        if condition.needs_stdout() {
            cmd.stdout(Stdio::piped());
        }
        if condition.needs_stderr() {
            cmd.stderr(Stdio::piped());
        }
    }

    let started = Instant::now();
    let Some(mut child) = cmd._spawn() else {
        if explicit_keepalive {
            ebog!("Failed to spawn: {}", cmd.display());
            prompt_enter(after);
        }
        return 1;
    };

    if bg {
        return 0;
    }

    let Some(condition) = auto_condition else {
        let ret = child.wait_for_code();
        if explicit_keepalive {
            prompt_enter(after);
        }
        return ret;
    };

    let stdout = child
        .stdout
        .take()
        .map(|pipe| capture::spawn_tee(pipe, false));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| capture::spawn_tee(pipe, true));
    let exit_code = child.wait_for_code();
    let elapsed = started.elapsed();
    let (stdout_nonempty, stderr_nonempty) = capture::drain(stdout, stderr);
    let outcome = RunOutcome {
        exit_code,
        elapsed,
        stdout_nonempty,
        stderr_nonempty,
    };
    if condition.evaluate(&outcome) {
        prompt_enter(after);
    }
    exit_code
}

/// Build the command for an action, with its stdio set up for `run`.
///
/// `envs` are the action's view envs; entries with an empty value stand for
/// unset variables and are skipped.
fn build_execution_command(
    command: &Resolved<'_>,
    run: &RunOpts,
    user_args: &PromptArgs,
    envs: &HashMap<String, String>,
    cfg: &Config,
) -> anyhow::Result<Command> {
    let bg = run.is_background();
    let mut cmd = build_command(command, user_args, envs, cfg, bg)?;

    if bg {
        cmd.detach();
    }
    let stdio = || if bg { Stdio::null() } else { Stdio::inherit() };
    cmd.stdin(stdio()).stdout(stdio()).stderr(stdio());
    Ok(cmd)
}

/// Build the command without attaching stdio or detaching it.
fn build_command(
    command: &Resolved<'_>,
    user_args: &PromptArgs,
    envs: &HashMap<String, String>,
    cfg: &Config,
    bg: bool,
) -> anyhow::Result<Command> {
    let bins_path = cfg.link_dir();
    let exec_cfg = &cfg.execute;

    let prog = if bg {
        exec_cfg.spawn_bg_with.as_ref()
    } else {
        exec_cfg.spawn_with.as_ref()
    };

    let mut cmd = if let Some(Program(path, args)) = prog {
        let command_str = match user_args {
            PromptArgs::RawShell(s) => format!("{command} {s}"),
            PromptArgs::Empty | PromptArgs::Literal(_) => command.to_string(),
        };
        let mut cmd = Command::new(path).with_args(args).with_arg(command_str);
        if let PromptArgs::Literal(s) = user_args {
            cmd = cmd.with_arg(s);
        }
        cmd
    } else {
        match command {
            Resolved::Program(path) => match user_args {
                PromptArgs::Empty => Command::new(path.as_ref()),
                PromptArgs::Literal(s) => {
                    let mut cmd = Command::new(path.as_ref());
                    cmd.arg(s);
                    cmd
                }
                PromptArgs::RawShell(s) => {
                    let shell_cmd = format!("{} {s}", quote(&path.to_string_lossy())?);
                    let shell = resolved()?;
                    let init_file = shell.kind.dialect().map(|d| cfg.generated_source(d));
                    build_shell_command(
                        &shell,
                        init_file.as_deref(),
                        &bins_path,
                        &shell_cmd,
                        exec_cfg.interactive_shell,
                    )
                }
            },
            Resolved::Shell(s) => {
                let shell = resolved()?;
                let init_file = shell.kind.dialect().map(|d| cfg.generated_source(d));
                build_shell_command(
                    &shell,
                    init_file.as_deref(),
                    &bins_path,
                    &append_shell_args(s, user_args)?,
                    exec_cfg.interactive_shell,
                )
            }
        }
    };

    // view envs first, so global `execute.envs` can override them
    let module_envs = envs.iter();
    let global_envs = exec_cfg.envs.iter().map(|(k, v)| (k, v));
    for (key, value) in module_envs.chain(global_envs) {
        if !value.is_empty() {
            cmd.env(key, value);
        }
    }

    // The resolved shell path is authoritative for actions that relaunch it.
    if let Ok(shell) = resolved() {
        cmd.env(SHELL_ENV, shell.path);
    }

    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// View envs are applied to the command, `execute.envs` wins on
    /// conflicts, and empty values (unset variables) are skipped.
    #[test]
    fn build_execution_command_applies_envs() {
        let mut cfg = Config::default();
        cfg.execute.envs = vec![
            ("COMMANDSHELL_TEST_SHARED".into(), "global".into()),
            ("COMMANDSHELL_TEST_GLOBAL_ONLY".into(), "g".into()),
            ("COMMANDSHELL_TEST_EMPTY".into(), String::new()),
        ];

        let envs = HashMap::from([
            ("COMMANDSHELL_TEST_SHARED".to_string(), "view".to_string()),
            ("COMMANDSHELL_TEST_VIEW_ONLY".to_string(), "m".to_string()),
            ("COMMANDSHELL_TEST_UNSET".to_string(), String::new()),
        ]);

        let cmd = build_execution_command(
            &Resolved::Program(Cow::Borrowed(Path::new("/bin/true"))),
            &RunOpts::new(),
            &PromptArgs::Empty,
            &envs,
            &cfg,
        )
        .unwrap();

        let mut applied: HashMap<String, String> = HashMap::new();
        for (key, value) in cmd.get_envs() {
            applied.insert(
                key.to_string_lossy().into_owned(),
                value.unwrap_or_default().to_string_lossy().into_owned(),
            );
        }

        assert_eq!(applied.get("COMMANDSHELL_TEST_VIEW_ONLY").unwrap(), "m");
        assert_eq!(applied.get("COMMANDSHELL_TEST_GLOBAL_ONLY").unwrap(), "g");
        assert_eq!(applied.get("COMMANDSHELL_TEST_SHARED").unwrap(), "global");
        assert!(!applied.contains_key("COMMANDSHELL_TEST_UNSET"));
        assert!(!applied.contains_key("COMMANDSHELL_TEST_EMPTY"));
    }
}
