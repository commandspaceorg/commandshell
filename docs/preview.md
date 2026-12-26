# Execution, Preview & Prompt Design

Cohesive specification for action execution lifecycles, background clipboard capture, multi-lens previews, and the argument prompt bar in `commandshell run`.

---

## 1. Execution Model

### Run Options (`RunOpts`)

| Axis         | Mode                 | Flags / Aliases     | Behavior                                                              |
| :----------- | :------------------- | :------------------ | :-------------------------------------------------------------------- |
| **Prompt**   | off *(default)*      | —                   | Executes immediately on `Enter`.                                      |
|              | on                   | `>`, `prompt`, `ii` | Opens the argument prompt bar on `Enter`.                             |
| **ExecMode** | `Normal` *(default)* | —                   | Foreground execution.                                                 |
|              | `KeepAlive`          | `ka`, `keep-alive`  | Foreground execution followed by a pause (`prompt_enter`).            |
|              | `Background`         | `bg`, `copy`        | Asynchronous in-picker execution; captures `stdout` to the clipboard. |

`ExecMode::KeepAlive` and `ExecMode::Background` are mutually exclusive; `prompt` (`>`) is orthogonal and combines with any `ExecMode`.

`Normal` foreground actions can also pause automatically when their outcome matches `[execute] auto_keepalive` (by default commands finishing in under 666ms). The action then behaves like `KeepAlive` without needing the `ka` flag; see [the `[execute]` options](local/shell.md#4-shell-execution-execute-config).

### Dispatch Matrix

Two acceptance bindings exist in the picker:

- **`Accept`** (`Enter`): standard execution according to the action's `RunOpts`.
- **`AlternateExecute`** (`Shift+Enter`, `Alt+Enter`): always opens the prompt bar, flips the lifecycle/foreground behavior, and forces `KeepAlive`.

| Action `RunOpts`    | `Enter` (`Accept`)                       | `Shift+Enter` / `Alt+Enter` (`AlternateExecute`) |
| :------------------ | :--------------------------------------- | :----------------------------------------------- |
| Normal              | fg → **quit**                            | prompt → fg (`ka`) → **return**                  |
| `>` (`prompt`)      | prompt → fg → **return**                 | prompt → fg (`ka`) → **quit**                    |
| `bg` (`copy`)       | bg (copy `stdout`) → **return**          | prompt → fg (`ka`) → **quit**                    |
| `>` + `bg` (`copy`) | prompt → bg (copy `stdout`) → **return** | prompt → fg (`ka`) → **quit**                    |

- `KeepAlive` (`ka`) follows the same quit/return lifecycle as `Normal` (with or without `>`), pausing for confirmation before returning to the picker or exiting. `Shift+Enter` submissions force `KeepAlive` and foreground execution, including double-flips back to standard mode.
- `--print` bypasses both prompting and execution, dumping the action metadata directly.

### Submission Inside the Prompt Bar

| Key                         | Prompt opened via `Enter` (on `>` action)                                    | Prompt opened via `Shift+Enter` / `Alt+Enter`                                                                                           |
| :-------------------------- | :--------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- |
| `Enter`                     | Submit with standard mode (`fg → return`, or `bg → copy` if `bg`).           | Submit with alternate mode and forced `KeepAlive` (`fg → return` for Normal; `fg → quit` for `>` / `bg`).                               |
| `Shift+Enter` / `Alt+Enter` | Submit immediately with alternate mode and forced `KeepAlive` (`fg → quit`). | Error toast (`err: unsupported`) by default; submits standard mode (still forcing `KeepAlive`) when `[input] allow_double_flip = true`. |
| `Esc` (`Quit`)              | Cancel prompt and restore picker.                                            | Cancel prompt and restore picker.                                                                                                       |

### Background (`bg` / `copy`) Task Lifecycle

Background tasks run asynchronously on the Tokio runtime while the picker stays interactive:

1. **Spawn**: `stdin` is `/dev/null`; `stdout` and `stderr` are piped. An atomic active-task counter increments for the duration of the child process.
2. **Persistent in-flight toast**: Upserts a non-ephemeral toast line `Running: <name>, <name>, ...` listing active action names in launch order (duplicates included; the toast is removed when no tasks remain). Cursor movement never clears this line.
3. **Success (`exit == 0`)**:
   - Writes `stdout` to the clipboard via **OSC 52** (with tmux DCS passthrough when `$TMUX` is set, targeting `/dev/tty` → `$SSH_TTY` → terminal `stdout`, matching `matchmaker-cli` / `fist`; trailing newline trimmed by default).
   - Removes the task from the `Running` list and pushes an **ephemeral** completion toast `Copied: <preview>` (first non-empty line, truncated to fit; or `Copied (empty)` when `stdout` is empty), cleared on cursor movement (`Up`/`Down`).
4. **Failure (`exit > 0` or spawn error)**:
   - Leaves the clipboard untouched.
   - Removes the task from the `Running` list and pushes an **ephemeral** error toast containing `stderr` followed by `stdout` (omitting empty streams), cleared on cursor movement (`Up`/`Down`).
5. **Active-task exit guard**:
   - With `[run] no_quit_with_background_tasks = true` (default), while one or more background tasks are running, command execution always returns to the picker instead: accepted commands run in-process (`InProcessExec`), prompt submissions dispatch with `quit = false`, and the picker shows these outcomes as `Run and return`. No `ConfirmOverlay` is shown for execution. Explicitly quitting the picker (e.g. `Esc`) still asks for confirmation:
     - Prompt: `Quit with N task(s) running?` with `[Yes] [No]` (default cursor on `No`).
     - Answering `Yes` sets a one-shot bypass flag and re-dispatches the intercepted exit action.
   - With `no_quit_with_background_tasks = false`, any **session-ending** `Quit` or `Accept` (including a quitting prompt submission) is intercepted by `ConfirmOverlay` using the same prompt and bypass flow.
   - Non-quitting actions (returning `>` runs, spawning another `bg` task, view navigation) do not prompt.

---

## 2. Preview Design

### Preview Lenses

Actions and views expose up to four distinct preview lenses:

| Lens                      | Availability                           | Action Content                                                                                                                                                                                                                                                                 | View Content                                                                                                             |
| :------------------------ | :------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------- |
| **`summary`** *(default)* | Always                                 | Short operational card: header, description, resolved command/alias, `RunOpts` (`prompt`, `bg`, `keep-alive`), concise plain tags. Omits source paths and compile internals.                                                                                                   | Compact view card: header, description, abstract, picker-visible action list (omits paths, `short`, `envs`).             |
| **`metadata`**            | Always                                 | Full reference card: description, command + variant, abbreviated source path (`@local`/`@remote`), `RunOpts` and `ActionOpts` (`nn`, `rw`), visibility, all tags (including triggers), parent view & effective view `[envs]`, remote ref (`@id`), and configured usage source. | Full view card: description, abstract, abbreviated source paths, `short`, `env keys`, all actions including hidden ones. |
| **`usage`**               | Only when a `HelpSource` is configured | Rendered output of the action's `HelpSource` (`help` command output or `@file` contents).                                                                                                                                                                                      | Not available.                                                                                                           |
| **`source`**              | Only when inspectable                  | Abbreviated path header styled **white italic** (`@local/...`), followed by the inspectable source text.                                                                                                                                                                       | White italic path header + `commandshell.toml` contents (when local).                                                    |

### Source Inspection Rules

- **Shell functions & aliases (`StoredPath::Source`, `Variant::None | Variant::Alias`)**: Show the abbreviated path header followed by the **full source file** (`.zshrc`/`.bashrc`/`.src`), scrolled to the function/alias's `start_line` (`source_span.0`).
- **Inline commands (`Variant::Cmd`)**: Show the abbreviated path header (`commandshell.toml`, `manifest.toml`, or source file) followed by the `cmd` string directly.
- **Executable files (`StoredPath::Bin`)**: Inspect the target file (capped at a safe read limit, e.g. 64 KiB). If valid UTF-8 with no NUL bytes, render the script text; otherwise treat the action as **non-inspectable** (binary executable).
- **Formatting**: Style the path header via `[preview_styles] source_path` (default: `{ fg = "White", modifier = "ITALIC" }`).

### Help Sources

`usage` is backed by one `HelpSource` value on `Action` / `Cmd`, configured through the single `help` field (`#[help]`, TOML `help`, manifests):

| Value         | Meaning                                                                        |
| :------------ | :----------------------------------------------------------------------------- |
| omitted       | `None`: no configured usage (inherits a bound remote action's help, if any)    |
| `@<path>`     | `File`: file-backed usage source, resolved relative to the declaring file      |
| anything else | `Command`: shell command template; `{}` expands to the resolved action command |

```rust
pub enum HelpSource {
    None,
    Command(String),
    File(PathBuf),
}
```

- The same string grammar and serde apply to source attributes, `commandshell.toml`, and remote manifests; there is no separate `#[carapace]` tag or `carapace` key.
- A bound remote action inherits its remote help when the local `help` is omitted.
- In the `usage` lens and the prompt usage pager (`Alt+H`):
  - `HelpSource::Command` runs the formatted help command (with `{}` substituted for the resolved command path).
  - `HelpSource::File` reads the file and renders its text. A future structured parser (e.g. carapace) consumes the same `File` source without changing the schema.

### Lens Cycling & Fallback Behavior

- **Cycling (`CyclePreviewMode`)**: Cycles through the lenses available for the **currently highlighted item**, automatically skipping `usage` when `HelpSource` is `None` and skipping `source` when non-inspectable.
- **Direct selection (`SetPreviewMode(mode)`)**: Selects a specific lens directly.
- **Sticky mode with `metadata` fallback**: Moving the cursor onto an item that does not support the active lens (`usage` or `source`) renders **`metadata`** for that item without clearing the user's chosen lens.
- **`?` (`SwitchPreview`)**: Continues toggling preview pane visibility as before.

---

## 3. Prompt Bar Design

### Overlay & Prompt Configuration (`MMConfig`)

Align `MMConfig` with `fist` by exposing shared overlay settings alongside per-overlay sections:

```toml
[overlay]
outer_dim = false
[overlay.frame]
sides = "ALL"
[overlay.layout]
percentage = [60, 30]
min = [10, 10]
max = [200, 30]
y_offset = 55

[menu]
# Outer menu frame inherits [overlay.frame] unless overridden
# Frame around the right-click menu search input. The default bottom padding
# reserves one blank line between the input and the choices.
query_frame = { padding = [0, 0, 1, 0] }

[confirm]
# Inherits base frame from [overlay.frame] unless overridden

[input]
# Standalone frame (default: all sides); does not inherit [overlay.frame]
prompt = "{cmd} "
separator = "·"
max_cmd_words = 3
allow_double_flip = false
```

- **`input.prompt`**: Template string rendered as the input prefix before the cursor.
  - Supports `{cmd}` (the action's resolved command string, e.g. `git checkout`) and `{name}` (the action display name).
  - **Command truncation**: Truncates `{cmd}` to at most `max_cmd_words` (default `3`) whitespace-separated words with a trailing `…`, and enforces a hard cap of `50%` of the prompt bar's inner width (falling back to `<first_word>…` or display-width truncation with `…` if still wider).
- **`input.separator`**: Optional single-character separator between footer hints (shipped config uses `·`; omitted separates hints with spaces).
- **Overlay inheritance**: `[menu]` and `[confirm]` store `Result<FrameSetting, PartialFrameSetting>` so unset frame fields inherit from `[overlay.frame]` during config loading. `[input].frame` is a plain `FrameSetting` (default all sides) and does not inherit `[overlay.frame]` (matching `fist`).

### Dynamic Prompt Footer

While the prompt bar is open, all prompt info lives in the **footer** (minimalist `[input] separator`-separated style with dim separators, muted labels, and DarkGray key hints), leaving the **toast** area free for runtime events (`Running:`, `Copied:`, `err: ...`) so opening a prompt never clears active background-task toasts.

The footer dynamically shows only what applies to the pending action and opened mode:

- **Submit effect(s)** (plain-language outcome, never vague):
  - Opened via `Enter` on `>`: `Run and return (Enter) · Run and exit (S-Enter)`
  - Opened via `Enter` on `>` + `bg`: `Background (Enter) · Wait for exit (S-Enter)`
  - Opened via `Shift+Enter` / `Alt+Enter` on Normal: `Run and return (Enter)`
  - Opened via `Shift+Enter` / `Alt+Enter` on `>`: `Run and exit (Enter)`
  - Opened via `Shift+Enter` / `Alt+Enter` on `bg` / `>` + `bg`: `Wait for exit (Enter)`
  - *(If `allow_double_flip = true`, the `S-Enter` hint is included in the last two cases too.)*
- **Shell-splitting status & toggle** *(always)*: `split: off (Ctrl+S)` / `split: on (Ctrl+S)` (reuses `RunAction::ToggleColumns`).
- **Usage pager** *(only when a `HelpSource` is configured)*: `usage (Alt+H)`.
- **Source pager** *(only when `source` is inspectable)*: `source (Alt+V)`.

The alias-edit prompt uses the same footer and separator: `Reset (Enter) · Clear (' ' + Enter) · Cancel (Esc)` when its input is empty, with the first hint switching to `Submit (Enter)` once text is entered.

Example rendered footer for a `>` action with both usage and inspectable source:

```text
Run and return (Enter) · Run and exit (S-Enter) · split: off (Ctrl+S) · usage (Alt+H) · source (Alt+V)
```

Closing the prompt restores the normal picker footer. Pressing the usage or source pager key leaves the terminal via `Interrupt::Execute` to open the pager (`crate::pager::page`) and returns directly to the still-open prompt bar with the typed input preserved.

### Shell-Splitting Semantics & Persistence

Prompt argument handling has two modes controlled by a per-action toggle (default **OFF**):

| Mode                          | Empty Input | Non-Empty Input (`raw`)                                                                                                            | Execution Path                                                                                                                                                                |
| :---------------------------- | :---------- | :--------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`split = off`** *(default)* | 0 args      | Single literal argument `[raw]` (spaces, quotes, apostrophes, `?`, `&`, `$`, backslashes passed verbatim).                         | `Resolved::Program`: `Command::new(path).arg(raw)`. `Resolved::Shell`: `shlex::try_quote(raw)` appended to command in `shell -c`.                                             |
| **`split = on`**              | 0 args      | Raw shell argument string appended verbatim (`<cmd> <raw>`) so flags, quotes, `$VAR`, `~`, globs, and pipes evaluate in the shell. | `Resolved::Shell`: `format!("{s} {raw}")` via `build_shell_command`. `Resolved::Program`: `format!("{} {raw}", shlex::try_quote(path))` routed through `build_shell_command`. |

> [!NOTE]
> Routing `Resolved::Program` through `build_shell_command` when `split = on` guarantees identical shell-splitting behavior across shell functions, inline `#[cmd]` actions, and executable scripts/binaries. When `split = off`, `Resolved::Program` still executes directly without a shell wrapper.

#### Persistence in `aliases.toml`

Per-action runtime overrides (`split` and `hide`) live alongside display aliases in `~/.config/commandshell/aliases.toml` using an untagged entry format that remains backwards-compatible with plain string entries and cannot collide with view names. An empty alias pin (`action = ""`) suppresses automatic alias generation for that action:

```toml
[git]
status = "st"
log = { alias = "lg", split = true }
commit = { split = false }
rebase = { hide = true }

[ai]
ask = { alias = "a", split = false }
```

- Toggling shell-splitting inside the prompt bar updates the live state immediately, updates the footer indicator, and persists the override to `aliases.toml`.
- Hiding an action (`RunAction::HideAction`, or `Hide` from the action context menu) sets `hide = true` in `aliases.toml` and removes it from the picker immediately. This runtime user-hide is completely independent of compile-time `H`/`hidden` visibility and `--tags` filtering. On a hidden action, the action context menu shows `Unhide` instead (`RunAction::UnhideAction`), which clears the flag.
- **`RunAction::UnhideAll`** (no default keybind; bindable in `mm.toml` and available as `Reveal all` in the action context menu): temporarily reveals user-hidden actions in the current picker session without modifying `aliases.toml`. `Reveal all` is only shown when at least one action currently has `hide = true` (and is not already revealed). None of `HideAction`, `UnhideAction`, or `UnhideAll` has a default keybind.
- Clearing an entry when no `alias` is present, `split` is unset/`false`, and `hide` is `false`/unset removes the action key (and prunes empty view tables), keeping `aliases.toml` tidy. An explicit empty alias (`alias = ""`) is preserved.
- Editing a display alias (`Alt+A`), toggling `split`, or toggling `hide` always preserves the other fields on that action.

---

## 4. Keybinds Summary

| Context | Key                                     | Action                                                                                                  |
| :------ | :-------------------------------------- | :------------------------------------------------------------------------------------------------------ |
| Picker  | `Enter`                                 | `Accept` (standard execution)                                                                           |
| Picker  | `Shift+Enter`, `Alt+Enter`              | `AlternateExecute` (always prompts; alternate lifecycle)                                                |
| Picker  | `?`                                     | `SwitchPreview(None)` (toggle preview pane)                                                             |
| Picker  | `Alt+P` *(default, configurable)*       | `CyclePreviewMode` (cycles available lenses; skips missing `usage`/`source`)                            |
| Prompt  | `Enter`                                 | Submit with opened mode                                                                                 |
| Prompt  | `Shift+Enter`, `Alt+Enter`              | Submit immediately in the opposite mode, forcing `KeepAlive` (double-flip gated by `allow_double_flip`) |
| Prompt  | `Ctrl+S` *(reuses `ToggleColumns`)*     | Toggle & persist shell-splitting (`off` ↔ `on`)                                                         |
| Prompt  | `Alt+H`                                 | Page action `usage` (when a `HelpSource` is configured)                                                 |
| Prompt  | `Alt+V` *(default, configurable)*       | Page action `source` (when inspectable)                                                                 |
| Prompt  | `Esc`                                   | Cancel prompt                                                                                           |
| Confirm | `y` / `n` / `←` / `→` / `Enter` / `Esc` | Confirm or cancel session-ending action while `bg` tasks are in flight                                  |
