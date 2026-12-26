# Shell Integration & Source Attributes

`commandshell` integrates with your interactive shell by compiling view source files into one generated script per dialect (`source.<dialect>`), symlinking/rewriting executables into `link_dir`, and emitting shell aliases and keybinds through configurable [postprocessors](postprocessors.md).

---

## 1. Shell Initialization (`commandshell init`)

Each invocation targets one **dialect** — `zsh`, `bash`, `fish`, or `posix` — chosen by the global `--shell <dialect>` option, then the `default_shell` setting in `config.toml` (a shell name, or `{ kind = "…", path = "…" }` to pin an executable), then `$SHELL`'s dialect. An unsupported login shell is an error naming the four dialects unless one of the other two is set.

The resolved shell is the full identity for the invocation, not only an artifact target: shell-backed actions and `shell:` [conditions](conditions.md) use it too. When `$SHELL` already is that shell, its exact executable is kept; a different dialect without a pinned `path` runs commands through that dialect's binary (`sh` for `posix`) found on `PATH`.

`commandshell init` prints the setup snippet for the selected dialect:

```sh
# zsh / bash
export PATH="<link_dir>:$PATH"
source "<data_dir>/source.zsh"

# posix
export PATH="<link_dir>:$PATH"
. "<data_dir>/source.posix"

# fish
set -gx PATH "<link_dir>" $PATH
source "<data_dir>/source.fish"
```

Add `eval "$(commandshell init)"` (or `commandshell init --shell bash | source`) to your shell startup file. Run `commandshell build` whenever views change to regenerate `link_dir` (`<data_dir>/bin`) and `source.<dialect>`.

Cache and artifacts are dialect-keyed (`views.<dialect>`, `source.<dialect>`), so several shell setups coexist from one configuration:

```sh
commandshell build --no-apply --shell zsh
commandshell build --no-scan --shell zsh
commandshell build --shell bash
```

### Completions

Building `commandshell` generates completion scripts in `assets/completions/`:

| Shell      | File                | Typical install location                      |
| :--------- | :------------------ | :-------------------------------------------- |
| Bash       | `commandshell.bash` | `~/.local/share/bash-completion/completions/` |
| Zsh        | `_commandshell`     | `${fpath[1]}/_commandshell`                   |
| Fish       | `commandshell.fish` | `~/.config/fish/completions/`                 |
| PowerShell | `_commandshell.ps1` | `$PROFILE`'s module directory                 |

Set `SKIP_COMPLETIONS=1` when building to skip generation.

---

## 2. Source Files

The file extension decides which dialect's artifact receives the file. Prefixing the filename (or its parent directory) with `_`, `!`, `=`, `>`, or `^` applies that default [option](actions-overview.md#2-options--prefixes) to every action in the file (`_` marks actions as `Lib`).

| Extension | `--shell zsh` | `--shell bash` | `--shell posix` | `--shell fish` |
| :-------- | :-----------: | :------------: | :-------------: | :------------: |
| `.zshrc`  |       ✓       |       —        |        —        |       —        |
| `.bashrc` |       —       |       ✓        |        —        |       —        |
| `.src`    |       ✓       |       ✓        |        ✓        |       —        |
| `.fish`   |       —       |       —        |        —        |      ✓\*       |

`*` Fish sources are routed to the fish dialect but not parsed yet: the source scanner only understands POSIX function grammar. `source.fish` still receives `{bin}` / `{cmd}` [postprocessor](postprocessors.md#2-bundled-processors) addenda.

Source files can define three kinds of actions:

### Shell Functions

Function headers are standard shell syntax:

```zsh
#[desc]: Check repository status
#[help]: git status --help
#[tags]: git, a:gst, key:^G
#[opts]: ka
status() {
    git status -sb "$@"
}
```

At `commandshell build` time:

- The function is renamed to `<view>-<name>` (or `_<view>-<name>` for `Lib`, or `<name>` if `NN` / `=` is set) and written to `source.<dialect>`.
- Functions indented inside a top-level conditional are still registered; helper functions declared inside an action's body are left untouched.
- Every `$${...}` template in emitted function bodies is expanded (see [templating](compile.md#4-templating)).

### Shell Aliases (`#[alias]`)

`#[alias]` begins an alias block. Every subsequent `alias <name>=...` line is indexed as an action until a blank line or non-`alias` line is reached:

```zsh
#[opts]: nn
#[alias]
alias gco="git checkout"
alias gcm="git commit -m"
```

- `#[opts]`, `#[cond]`, `#[help]`, and `#[tags]` persist across the alias block; `#[desc]` / `#:` is cleared after each alias line.
- `Lib` (`_`) and `#[alias]` are mutually exclusive.

### Inline Launcher Commands (`#[cmd]`)

`#[cmd]` marks the following `name() { ... }` block as an inline command snippet for the `commandshell` picker only:

```zsh
#: Interactive branch checkout
#[cmd]
#[opts]: prompt
switch() {
    git checkout
}
```

`#[cmd]` blocks are omitted from `source.<dialect>` and `link_dir`, but still match postprocessor templates — `{cmd}` resolves only for single-line bodies (multiline bodies warn and skip).

---

## 3. Source Attributes

Attributes are placed on lines immediately preceding a function, `#[alias]` block, or `#[cmd]` block. Dangling attributes at EOF or before an unrelated line fail parsing.

| Attribute                             | Description                                                                                                                                                                                                                                                                                                                                              |
| :------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#[desc]: <text>`                     | Single-line action description (cannot be redeclared).                                                                                                                                                                                                                                                                                                   |
| `#: <text>`                           | Multiline description; each `#:` line appends to `desc` with a newline (cannot be mixed with `#[desc]:`).                                                                                                                                                                                                                                                |
| `#[help]: <cmd \| @path>`             | Preview command (`{}` is replaced with the action), `@path` for a file-backed usage source (relative to this file).                                                                                                                                                                                                                                      |
| `#[tags]: <tag>, ...`                 | Action tags: plain metadata tags plus [postprocessor triggers](postprocessors.md#1-tag-triggers). Commas may be escaped (`\,`); every other backslash is preserved so `key:\C-e` survives verbatim. Multiple `#[tags]:` lines accumulate.                                                                                                                |
| `#[opts]: <opt1,opt2>`                | Comma-separated [action and run options](actions-overview.md#2-options--prefixes) (`H`, `NN`, `RW`, `>`, `ka`, `bg`).                                                                                                                                                                                                                                    |
| `#[cond]: <filters>` (or `#[conds]:`) | Space-separated conditions (`os:`, `distro:`, `arch:`, `host:`, `kernel:`, `shell:`, `bin:`, `KEY=val`, or `KEY!=val`; a `!` inside the value negates it (`os:!linux`), trailing `*` is a prefix). Static conditions skip the action if unsatisfied; env conditions are evaluated at runtime (see [conditions](conditions.md#1-source-conditions-cond)). |
| `#[alias]`                            | Starts a shell alias block.                                                                                                                                                                                                                                                                                                                              |
| `#[cmd]`                              | Marks the next `name() { ... }` block as a launcher-only inline command.                                                                                                                                                                                                                                                                                 |

---

## 4. Shell Execution & `[execute]` Config

When `commandshell` runs a shell-backed action (`#[cmd]`, `#[alias]`, or shell function) or a `#[help]` preview command, `build_shell_command` invokes the resolved shell with `link_dir` prepended to `PATH` and `source.<dialect>` loaded:

| Shell                                                      | Initialization Mechanism                                       |
| :--------------------------------------------------------- | :------------------------------------------------------------- |
| `zsh`, `bash`, `sh`, `dash`, `ash`, `ksh`, `mksh`, `pdksh` | `. '<source>'; eval '<command>'`                               |
| `fish`                                                     | `source "<source>"; <command>`                                 |
| `pwsh`, `powershell`, `cmd`                                | no generated source; runs as `$SHELL`                          |
| anything else                                              | error unless `--shell`/`default_shell` names a supported shell |

For `bash`, `-O expand_aliases` is always passed. Shells without a dialect have no generated source, so their commands run without an init file.

Every action command (including `@<file>` programs) and `#[help]` preview is run with `COMMANDSHELL_SHELL` set to the resolved shell executable path, after view `[envs]` and `execute.envs`, so configured environments cannot override it. Use it to relaunch the exact shell commandshell resolved, for example `exec "$COMMANDSHELL_SHELL" -l`.

### `[execute]` Options

- **`interactive_shell`** *(bool, default `false`)*: Passes `-i` to shells that have a dialect so user init files (`.zshrc`, `.bashrc`) are sourced.
- **`spawn_with` / `spawn_bg_with`**: Optional wrapper program used to spawn commands (or background commands) instead of running them directly.
- **`envs`**: Global `[execute.envs]` pairs applied after view `[envs]` (empty string `""` inherits from the ambient environment).
- **`auto_keepalive`** *(string, default `"time < 666ms"` from the bundled config; empty in code)*: Pause for confirmation (`prompt_enter`) after a foreground `Normal` action whose process outcome matches the expression. Background (`bg`) actions are unaffected, and explicit `ka`/`keep-alive` actions always pause. Set it to `""` to disable automatic pausing.

  Expressions combine predicates with `&` (and), `|` (or), and `!` (not); parentheses group, with `!` binding tightest, then `&`, then `|`:

  | Predicate           | True when                                                                                                      |
  | :------------------ | :------------------------------------------------------------------------------------------------------------- |
  | `stdout` / `stderr` | The command wrote at least one byte to that stream.                                                            |
  | `time < 1000ms`     | Its execution time compares true against the duration (`ms` or `s`; supports `<`, `<=`, `>`, `>=`, `=`, `!=`). |
  | `exit = 0`          | Its exit code compares true (supports `=`, `!=`, `<`, `<=`, `>`, `>=`).                                        |

  The bundled default pauses on fast executions regardless of exit code and captures nothing. Narrow it to failures with `exit != 0`, or add `stderr` / `stdout` to require output (e.g. `time < 666ms & exit != 0 & stderr`).

  > [!WARNING]
  > Referencing `stdout` or `stderr` pipes that stream and tees it back to the terminal, so the child no longer sees a TTY on it. TUI programs (ratatui/crossterm apps, pagers, color detection) that render to or check that stream will misbehave or fail to launch. Stdin and unreferenced streams stay inherited.
