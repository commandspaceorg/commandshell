# `commandshell.toml` (View File Reference)

Every [view](views.md) directory is marked by a `commandshell.toml` file (an empty or comment-only file is valid). It configures view metadata, environment variables, inline/decorated actions, and inclusions from other views. The global `config.toml` sections that drive `commandshell run` and shell generation are documented at the end of this page.

---

## 1. Top-Level Fields

```toml
short = "g"
desc = "Git workflows"
abstract = "Common git helpers and shortcuts"
auto_alias = false

# Keybinds registered for launching `commandshell run <view>`
keys = ["^G"]
```

| Field        | Type       | Description                                                                                                                            |
| :----------- | :--------- | :------------------------------------------------------------------------------------------------------------------------------------- |
| `short`      | `string`   | Short alphanumeric namespace prefix (equivalent to `@short` on the folder name). Emits `<short>-<action>` instead of `<id>-<action>`.  |
| `desc`       | `string`   | Short description shown in the view picker.                                                                                            |
| `abstract`   | `string`   | Longer summary shown in view previews.                                                                                                 |
| `auto_alias` | `bool`     | Enables or disables automatic display-alias generation for unpinned actions in this view (`false` by default).                         |
| `visible`    | `bool`     | Overrides default visibility for all actions in this directory (both `[actions]` and scanned files). Compile-time, per-directory only. |
| `keys`       | `string[]` | Keybinds registered for launching `commandshell run <view>`.                                                                           |

- **Reserved view names**: Top-level view names `actions`, `views`, `themes`, and `remote` are reserved.
- **Folder prefix `_` (`lib` views)**: In a `_`-prefixed view directory, plain (non-`_`) actions in `[actions]` are rejected; only `_`-prefixed `Lib` actions are allowed.

---

## 2. Environment Variables (`[envs]`)

```toml
[envs]
GIT_PAGER = "less -R"
GITHUB_TOKEN = "" # empty string inherits from the ambient environment
```

- Values are applied when running actions in the view.
- An empty string `""` inherits the variable from the current environment (and emits a warning at scan time if the variable is unset).
- Global `[execute.envs]` in the main `commandshell` config overrides view `[envs]` on key conflicts.

---

## 3. Actions (`[actions.<key>]`)

Use `[actions.<key>]` to declare an inline `#[cmd]`-style action or bind an installed remote action (`cmd = "@<id>"`). Config actions are visible by default and scanned file-backed actions are hidden by default; setting `visible = true` or `visible = false` in this directory overrides the default for both. Redeclaring an action name is a scan error unless `commandshell build --allow-overrides` is passed (last declaration wins):

```toml
[actions.status]
desc = "Show working tree status"
cmd = "git status -sb"
opts = ["ka"]
tags = ["git", "key:^G", "a:gst"]
```

### Action Key Prefixes

- `actions.<name>` → normal action `<name>` (`"."` is reserved and cannot be used as an action name).
- `actions._<name>` → `Lib` action (`_<view>-<name>`), hidden from the picker.
- `actions."\\<name>"` → escapes a literal leading `_`, `-`, or `*` as a normal action.

### Action Fields

| Field  | Type                  | Description                                                                                                                                                                                                                                                        |
| :----- | :-------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `desc` | `string`              | Description shown in the picker.                                                                                                                                                                                                                                   |
| `cmd`  | `string` *(required)* | Inline command string (`Variant::Cmd`) or `@<id>` remote binding. Inline commands are available only through the `commandshell` launcher/runner (the command itself is not emitted to `link_dir`/`source.<dialect>`, but `{cmd}` postprocessor addenda still are). |
| `tags` | `string[]`            | Tags: plain metadata tags plus postprocessor triggers (`key:^G`, `a:gst` / `alias:gst`). See [tag triggers](postprocessors.md#1-tag-triggers).                                                                                                                     |
| `help` | `string`              | Preview command (`{}` placeholder) or `"@path"` for a file-backed usage source (relative to this file).                                                                                                                                                            |
| `opts` | `string[]`            | [Action and run options](actions-overview.md#2-options--prefixes) (e.g. `["H", "NN", "RW", "ka", "bg", "prompt"]`).                                                                                                                                                |

### Tags on Remote Bindings

When an action binds a remote action with `cmd = "@<remote-id>"`, its local `tags` follow these rules:

- **omitted**: the remote action's tags are inherited (tag values that are not plain `[a-z0-9_/-]+` are filtered out of remote manifests, so inherited tags never carry postprocessor triggers);
- **`tags = []`**: clears the inherited tags to none;
- **`tags = [...]`**: replaces the inherited tags completely.

---

## 4. Inclusions (`[[include]]`)

`[[include]]` pulls another view or specific actions from another view (including the implicit `remote` view) into the current view's picker view.

```toml
# Include a whole view as a nested submenu under its own ID (defaults to actions = { "." = "" })
[[include]]
view = "langs/py"

# Include a view under a custom entry name, plus selected inline actions (with optional renames)
[[include]]
view = "docker"
actions = { "." = "dk", ps = "containers", logs = "" }

# Include specific remote actions with friendly display names
[[include]]
view = "remote"
actions = { git-branch-clean = "clean branches", port-kill = "kill port" }

# Inline all invokable actions from a view, renaming one, excluding another, and keeping the submenu
[[include]]
view = "utils"
flat = true
actions = { "." = "", backup = "bak", prune = "" }
```

| Field     | Type                                      | Description                                                                                                                                                                                                                                                                                                                                      |
| :-------- | :---------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `view`    | `string` *(required)*                     | Target view ID (or relative path like `"./sub"`). Cannot be empty or `"."`.                                                                                                                                                                                                                                                                      |
| `actions` | `string \| string[] \| { target = name }` | Also accepts singular `action`. Key `"."` refers to the target view submenu itself. When `flat = false`, selects included items (`""` keeps the original name; omitting both `flat` and `actions` defaults to `{ "." = "" }`). When `flat = true`, non-empty values rename, `""` excludes the action, and `"."` still includes the view submenu. |
| `flat`    | `bool`                                    | When `true`, inlines all invokable actions from `view` into this view (subject to renames/exclusions in `actions`).                                                                                                                                                                                                                              |

Including a view that has no runtime-visible actions as a submenu (`"."`) or with `flat = true` emits a scan warning because its picker page or flat expansion would be empty. Scanned actions are hidden by default while `[actions]` entries are visible by default; set `visible = true` in the view's `commandshell.toml` (or mark individual actions visible) to surface scanned actions. Explicitly selecting hidden actions by name still works and does not warn.

---

## 5. Global Config (`config.toml`)

The bundled `assets/config/config.toml` supplies the `[run]` and `[execute]` defaults (including `[execute] auto_keepalive`; see [the `[execute]` options](local/shell.md#4-shell-execution-execute-config)): an omitted section takes its bundled values (also when your config file doesn't exist yet), but a declared section replaces them wholesale. `[postprocessors]` follows the same wholesale-replacement rule and is documented in [the postprocessor reference](postprocessors.md#3-configuration-postprocessorsname).

Run `commandshell config path` to print the resolved config, picker config, and directory paths. `COMMANDSHELL_CONFIG_DIR`, `COMMANDSHELL_CACHE_DIR`, and `COMMANDSHELL_STATE_DIR` override the config, cache, and state directories when they point to existing directories. Run `commandshell config dump` to write missing default config and picker config files when stdout is a TTY, or to print the resolved `config.toml` when piped.

### `default_shell`

```toml
default_shell = "zsh" # zsh | bash | fish | posix | sh | dash | ksh | pwsh | cmd | …
# or pin the executable:
default_shell = { kind = "bash", path = "/opt/bash-5.3/bin/bash" }
```

`default_shell` is the shell commandshell generates artifacts for and runs actions in. It is a top-level key, not a section field; the value is either a shell name or a `{ kind, path }` table. A bare name takes the executable from `$SHELL` when the kind matches, otherwise from `PATH`; `sh`, `dash`, `ash`, `ksh`, `mksh`, and `pdksh` all declare the `posix` kind and resolve the `sh` binary, so pin a `path` to run a specific implementation. A `path` must be absolute and is used as-is. The global `--shell` flag overrides the kind (a pinned path is kept when its kind matches); when neither is set, `$SHELL` is used. The resolved shell also drives `shell:` [conditions](conditions.md). Commands that only need an artifact dialect (`build`, `list`, `config`, `init`) work without the executable; running actions reports when it is not on `PATH`.

### `[run]`

```toml
[run]
default_tags = ["!key:*"]
no_quit_with_background_tasks = true
```

`no_quit_with_background_tasks` keeps command execution in the picker while background tasks are running: accepted commands run in-process and return to the picker, and prompt submissions do not quit or show the quit confirmation overlay. Explicitly quitting the picker (`Esc`) while tasks are running still prompts for confirmation. When `false`, session-ending actions are intercepted by the background-task quit confirmation instead.

`default_tags` is the tag filter `commandshell run` applies when `--tags` is omitted. Passing any `--tags` drops `default_tags` completely, so `run --tags 'key:*'` shows keybound actions and `run --tags '*'` shows every invokable action, untagged ones included. `list` and `registry` ignore `default_tags` and filter only on explicit `--tags`.

Patterns are comma-separated: `!` negates, a trailing `*` is a prefix match, a bare `*` matches everything (including untagged actions), and everything else is literal. Alias triggers normalize, so `--tags 'a:*'` and `--tags 'alias:*'` are equivalent.
