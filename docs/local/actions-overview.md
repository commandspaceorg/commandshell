# Actions & Execution Strategies

An **action** is any command `commandshell` can index and execute—an executable script/binary, a shell function, a shell alias, or an inline command snippet.

---

## 1. Defining Actions

Actions come from three sources inside a [view](views.md) directory:

### A. Executables

Any file with executable permissions (`chmod +x`) is scanned as a binary action. Its metadata is encoded in the filename:

```text
[prefix]name[@desc[@opts]][.ext]
```

- **`prefix`** (optional): Single-character shorthand (`_`, `!`, `=`, `>`, `^`).
- **`name`** (required): Action name.
- **`@desc`** (optional): Description shown in the picker.
- **`@opts`** (optional): Comma-separated [options](#2-options--prefixes).
- **`.ext`** (optional): Stripped from the emitted binary name unless escaped (e.g. `script\.py`).

Examples:

- `status` → name `status`
- `=curl@Quick curl wrapper` → `NN` (`no-namespace`) action `curl`
- `deploy@Deploy to prod@ka,rw.sh` → `deploy` with `KeepAlive` + `Rewrite`

### B. Source Files (`*.zshrc`, `*.bashrc`, `*.src`)

Source files are scanned for shell functions, aliases, and `#[cmd]` blocks. The extension selects the [dialects](shell.md#2-source-files) the file is emitted into (`.zshrc` → zsh, `.bashrc` → bash, `.src` → zsh/bash/posix). Prefixing the filename with `_`, `!`, `=`, `>`, or `^` applies that option to all actions in the file. See [Shell Integration & Source Attributes](shell.md#2-source-files) for the full parsing and emission rules; the attribute table below is a summary.

#### Shell Functions

Function headers are ordinary shell syntax, so a source file is valid standalone shell script before `commandshell build` touches it:

```zsh
#[desc]: Check repository status
#[help]: git status --help
#[tags]: git, a:gst
#[opts]: ka
status() {
    git status -sb "$@"
}
```

- Functions may be indented inside a top-level conditional (`if ...; then`) and are still registered.
- Helper functions declared *inside* an action's `{ ... }` body are part of that body: they are neither registered as actions nor renamed. File-scope helpers use a leading `_` (`_helper() {`) and compile as `Lib` actions.
- A `$` or `@` in a function header is a scan error: both are excluded from shell function-name characters.
- At apply time `commandshell` renames the function to `<view>-<name>` (or `_<view>-<name>` for `Lib` actions, `<name>` under `NN`) and concatenates it into `source.<dialect>`.

#### Shell Aliases (`#[alias]`)

Mark a block of `alias` lines with `#[alias]`. The block ends at the next blank line or non-`alias` line:

```zsh
#[alias]
alias gco="git checkout"
alias gcm="git commit -m"
```

#### Inline Launcher Commands (`#[cmd]`)

Use `#[cmd]` to define a shell snippet that is **only** available from the `commandshell` launcher/runner and is never emitted to `link_dir` or `source.<dialect>`:

```zsh
#: Interactive fuzzy branch checkout
#[cmd]
#[opts]: prompt
switch() {
    git checkout
}
```

#### Supported Source Attributes

Summary of the attributes; see [Source Attributes](shell.md#3-source-attributes) for full parsing and redeclaration details.

| Attribute                             | Description                                                                                                                                                                                                                                                                                                                                              |
| :------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#[desc]: <text>` or `#: <text>`      | Single-line or multiline action description (`#:` appends lines).                                                                                                                                                                                                                                                                                        |
| `#[help]: <cmd \| @path>`             | Preview command (use `{}` as placeholder), `@path` for a file-backed usage source (relative to this file).                                                                                                                                                                                                                                               |
| `#[tags]: <tag>, ...`                 | Tags: plain metadata tags (`git`, `vcs/clean`) plus postprocessor triggers (`key:^G`, `a:gst` / `alias:gst`). Multiple lines accumulate. See [tag triggers](postprocessors.md#1-tag-triggers).                                                                                                                                                           |
| `#[opts]: <opt1,opt2>`                | Comma-separated action and run options.                                                                                                                                                                                                                                                                                                                  |
| `#[cond]: <filters>` (or `#[conds]:`) | Space-separated filters (`os:`, `distro:`, `arch:`, `host:`, `kernel:`, `shell:`, `bin:`, `KEY=val`, or `KEY!=val`; a `!` inside the value negates it (`os:!linux`), trailing `*` is a prefix). Unmet static conditions skip emitting the action; env conditions filter run views at runtime (see [conditions](conditions.md#1-source-conditions-cond)). |

### C. `commandshell.toml` (`[actions.<key>]`)

You can declare inline `#[cmd]`-style actions or remote bindings (`cmd = "@<id>"`) directly in `commandshell.toml`:

```toml
[actions.logs]
desc = "Tail service logs"
cmd = "journalctl -u my-service -f"
opts = ["bg"]
tags = ["key:^L", "a:log"]
```

Prefix `<key>` with `_` for a `Lib` action (or `\name` to keep a literal leading `_`, `-`, or `*`).

---

## 2. Options & Prefixes

Options are split into **ActionOpts** (compilation/visibility) and **RunOpts** (runtime execution lifecycle).

### Action Options

| Flag | Aliases        | Prefix | Effect                                                                                                      |
| :--- | :------------- | :----- | :---------------------------------------------------------------------------------------------------------- |
| `H`  | `hidden`       | `^`    | Hides the action from the `commandshell run` picker while still emitting it to `PATH` / `source.<dialect>`. |
| `NN` | `no-namespace` | `=`    | Emits the action as `<name>` instead of `<view>-<name>`.                                                    |
| `RW` | `rewrite`      | `!`    | Rewrites `$${...}` templates (and strips `#` comments if configured) into `link_dir`.                       |
| —    | —              | `_`    | Marks the action as `Lib` (`_<view>-<name>`), hidden from the picker and intended for internal use.         |

### Run Options

| Axis         | Mode                 | Flags / Aliases     | Behavior                                                                                                  |
| :----------- | :------------------- | :------------------ | :-------------------------------------------------------------------------------------------------------- |
| **Prompt**   | off *(default)*      | —                   | Runs the action immediately.                                                                              |
|              | on                   | `>`, `prompt`, `ii` | Collects arguments in the picker's input bar before running.                                              |
| **ExecMode** | `Normal` *(default)* | —                   | Replaces/waits for the process normally.                                                                  |
|              | `KeepAlive`          | `ka`, `keep-alive`  | Waits for completion and pauses for confirmation (`prompt_enter`).                                        |
|              | `Background`         | `bg`, `copy`        | In picker: runs async and copies `stdout` to clipboard; direct execution detaches with `/dev/null` stdio. |

---

## 3. Execution Strategies

Launch the TUI picker with:

```sh
commandshell run <view> [--rescan] [--print] [--tags <patterns>] [--shell <dialect>]
```

- `--tags <patterns>` filters the picker by tag; when omitted, `[run] default_tags` applies.
- `--shell <zsh|bash|fish|posix>` selects the dialect whose compiled views and generated source are used, and the shell actions run in; it defaults to `default_shell`, then `$SHELL`.
- `--print` dumps the selected action instead of executing it (see below).

### How Actions Resolve

1. **Executable (`StoredPath::Bin`)**: Executes the compiled file in `link_dir` (or falls back directly to the original scanned path if `link_dir` has not been materialized yet).
2. **`#[cmd]` / `#[alias]`**: Executed via the configured shell (`build_shell_command`, which sources `source.<dialect>` and prepends `link_dir` to `PATH`).
3. **Shell Function (`Variant::None`)**: Invokes `<view>-<name>` inside the configured shell with `source.<dialect>` loaded.

### Environment Variables

View `[envs]` from `commandshell.toml` are applied first, then global `[execute.envs]` overrides them. Entries with an empty string `""` inherit from the ambient environment rather than overwriting it.

### Picker Execution Modes

- **`Enter` (`Accept`)**: Exits the TUI and executes the action.
  - `Normal` runs via `exec` (or `spawn_with` if configured).
  - `KeepAlive` spawns, waits for exit, and prompts to continue.
  - `Background` detaches and exits immediately.
- **`Shift+Enter` / `Alt+Enter` (`AlternateExecute`)**: Always opens the prompt bar, flips the lifecycle/foreground behavior, and forces `KeepAlive` (for `Normal` actions: prompt then run and return; for `>`/`bg` actions: run foreground then exit).

### Print Mode (`--print`)

`commandshell run <view> --print` drives the same picker but dumps the chosen action instead of running it (prompt actions are not prompted):

```text
view:    vcs
action:  status
variant: cmd
opts:    none | prompt, keep-alive, background
tags:    git, key:^g
command: git status -sb          (the link_dir path for a `Bin` action)
```

See [the picker guide](picker.md) for picker views, keybinds, theming, and `aliases.toml` display alias overrides.
