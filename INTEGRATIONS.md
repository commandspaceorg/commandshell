# `commandshell` CLI contract

External surfaces drive `commandshell` as a subprocess. This file is the contract between them;
breaking a name here breaks a GUI at runtime, not at build time.

## Callers

| Caller                      | Invocation                             |
| :-------------------------- | :------------------------------------- |
| CommandSpace (TUI)          | `run <view>` — each tab's program      |
| Commandspace Settings (GUI) | everything below, one binary call each |

Both resolve the binary through `commandspace_config::paths::commandshell_path()`:
`$COMMANDSPACE_COMMANDSHELL_PATH` → bundled `Resources/bin/commandshell` → `which commandshell`.

## Conventions

- `--json` should print exactly one JSON document on stdout.
- Human-facing prose goes to stderr. Non-zero exit means the command failed and its reason is on
  stderr; callers show stderr verbatim (falling back to stdout when stderr is empty).
- Exit 0 means the side effects landed. Settings runs `build` after every mutation, so a
  command that writes views without scanning leaves the compiled cache stale.
- **Additive only.** New fields are fine.

## Invocations

| Args                          | Consumer     | Output                                                    |
| :---------------------------- | :----------- | :-------------------------------------------------------- |
| `config path --json`          | Settings     | paths and defaults (resolved config/config dirs included) |
| `list --json`                 | Settings     | installed views with their actions                        |
| `registry --json [--refresh]` | Settings     | filtered catalog index                                    |
| `download --json <id>`        | Settings     | install plan + dependency report, no side effects         |
| `download --yes <id>`         | Settings     | installs; text report                                     |
| `update --yes [<id>]`         | Settings     | updates; text report                                      |
| `remove <id> --prune`         | Settings     | removes; text report                                      |
| `build`                       | Settings     | rescans and recompiles (defaults to the `$SHELL` dialect) |
| `run <view>`                  | CommandSpace | takes over the tty; `run main` by default                 |

### `config path --json`

`local_dir`, `remote_dir`, `remote_manifest_path`, `libexec_dir`, `views_cache_path`,
`main_config_path`, `official_repo`, `registry_url`, `default_auto_alias` — see
`handle_config_path` in `src/cli/handlers/mod.rs`. `views_cache_path` is the cache of the selected
`--shell` dialect (defaulting to `$SHELL`).

Settings reads `local_dir`, `remote_dir`, `main_config_path` and `default_auto_alias`; the rest is
path plumbing.

### `list --json`

Array of `{id, short, desc, source: "local" | "remote", path, actions: [{id, name, pack, desc,
tags, remote_ref, version, is_official, source, sha256}]}` — see `view_summaries` in
`src/cli/handlers/list.rs`. Lib and skip actions are already filtered out. Pack members live flat
in the `remote` view under `<pack>/<sub-id>` with `pack: "<pack>"` (`null` for standalone actions).

### `registry --json`

The registry index (`schema_version`, `generated_at`, `tags`, `actions`) after ID-prefix host
filtering (packs by pack ID prefix only) and `--tags` filtering. Only fetched with `--refresh`;
otherwise served from the ETag cache.
Each action carries catalog summary fields (`id`, `name`, `desc`, `notes`, `version`, `authors`,
`license`, `tags`), `kind` (`"cmd"`, `"script"`, or `"pack"`), `pack_members: [{id, name?}]`
for packs, and `sha256` (the `actions/<id>.zip` archive digest). Invocation details (`cmd`,
`actions`, `opts`, `help`, `conditions`) live in the archive's `action.toml`.

### `download --json`

`DownloadCheckReport` (`src/remote/install_plan.rs`): action metadata (`id`, `name`, `desc`,
`version`, `authors`, `license`, `tags`), `exec_kind` (`"cmd" | "script" | "pack"`), `exec_preview`,
`opts`, `sha256` (archive digest), `resolved_url`, `is_official`, `official_repo`, `already_installed`,
`installed_version`, `all_green`, and `dependencies` (`system_checks`, `command_checks`,
`env_checks`, each a map of `{status: Passed | Incompatible | MissingRequired | MissingOptional,
details}`).

A pack also carries `sub_actions: [{id, desc, dependencies}]` (`<pack>/<sub-id>` and that member's
own `[actions.<sub-id>.conditions]`), omitted when empty. Pack entries have no top-level
conditions (`dependencies` is empty); member findings are advisory for the atomic pack install.
Required env findings are `MissingRequired` in `env_checks`; `required = false` findings are
`MissingOptional`.

### `doctor --json`

One entry per installed remote action: `{id, compatible, missing_entry, conditions, members}`,
where `conditions` is the `DependencyReport` above and `members` lists every pack sub-action as
`{id, desc, conditions}`. `all_green` is false when any entry or member has a `shell`
incompatibility or missing required dependency (including required env conditions). Host scope
is carried by the action/pack ID prefix, not `conditions`.

## Main view file

`main_config_path` (`<local_dir>/main/commandshell.toml`) is shared state: Settings loads and
rewrites it directly and asks `commandshell` only for its path.

- Top level: `auto_alias`, `envs`, `include`.
- `include` entries: `{view, actions, flat}` — `actions` maps an action to a rename, `""` keeps the
  name when `!flat` or excludes it when `flat`, `"."` is the view submenu.
- `actions.<name>`: `{desc, cmd, opts, tags, help}`. Settings maps UI flags onto
  `cmd = "@<remote-id>"` (remote bind) and `opts = ["prompt" | "bg" | "keep-alive" | "hidden"]`,
  and preserves `_`-prefixed lib actions verbatim. Shell aliases and keybinds are expressed as
  `tags = ["a:<alias>", "key:<key>"]`; on a remote bind, an omitted `tags` inherits the remote
  action's tags, `tags = []` clears them, and `tags = [...]` replaces them.

`ConfigAction` is `deny_unknown_fields`, so an unknown key under `[actions.<name>]` aborts the
whole file and the main view silently falls back to defaults. Land the commandshell parser change
before the Settings writer emits a new key.
