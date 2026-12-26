# Publishing & Installing Actions

Remote actions are authored as atomic action folders in the registry repository (`commandspaceorg/actions`), bundled into one `actions/<id>.zip` archive per folder by the site builder, and installed into the read-only local remote library (`~/.commandshell/remote/`).

---

## 1. Action Folder Layout

Each published action is an `actions/<id>/` folder containing `action.toml` plus any files it needs. Every file in the folder is bundled into the action's archive and installed with the action.

```text
actions/
├── git-branch-clean/
│   ├── action.toml        # id = folder name ("git-branch-clean")
│   └── run.sh             # entrypoint referenced by cmd = "@run.sh"
└── port-kill/
    └── action.toml        # inline cmd action
```

- Action IDs are lowercase alphanumeric slugs (`^[a-z0-9][a-z0-9-]*$`), matching the `actions/<id>/` folder name. Host scope is a positional ID prefix `<os>,<arch>,<distro>.<slug>` (empty fields allowed, e.g. `linux,x86_64.packages`, `unix.raijin`, `,,ubuntu.id`); pack sub-action IDs are plain slugs.
- `cmd` is required: either an inline shell command (`cmd = "lsof ..."`) or `@<file>` (`cmd = "@run.sh"`) pointing to a file inside `actions/<id>/`.
- The official actions site (`commandshell-site`) builds `index.json` and a deterministic `actions/<id>.zip` archive for every folder from `commandspaceorg/actions`, recording the archive's `sha256` and catalog summary fields in the index.

---

## 2. `action.toml` Reference

Inline command example (`actions/port-kill/action.toml`):

```toml
name = "kill port"
desc = "Terminate the process listening on a given TCP port"
version = "0.1.0"
authors = ["commandspaceorg"]
license = "MIT"
tags = ["network", "system"]
cmd = "sh -c 'pids=$(lsof -ti tcp:\"$1\") && [ -n \"$pids\" ] && kill -9 $pids' _"
opts = ["prompt", "ka"]

[conditions]
shell = "posix"
bin = ["lsof"]
```

Script entrypoint example (`actions/git-branch-clean/action.toml`):

```toml
name = "clean branches"
desc = "Delete local git branches already merged into the current branch"
version = "0.1.0"
authors = ["commandspaceorg"]
license = "MIT"
tags = ["git"]
cmd = "@run.sh"
opts = ["ka"]

[conditions]
shell = "posix"
bin = [
  "git",
  # { name = "delta", required = false, install = "cargo install git-delta", notes = "Syntax-highlighted diffs" },
]

[conditions.env]
# XDG_SESSION_TYPE = "wayland"                                      # exact match
# NO_SLEEP = { not_equals = "true" }                                # inequality match
# GITHUB_TOKEN = { equals = "token", notes = "API token", required = false }
```

### Fields

- **`cmd`** *(required unless `[actions]` is set)*: Inline shell command, or `@<file>` relative to `actions/<id>/`. Mutually exclusive with `[actions]`.
- **`[actions.<sub-id>]`** *(optional, pack manifest)*: Declares a multi-action pack sharing top-level metadata, `opts`, and `tags`. Each sub-action specifies `cmd` (inline or `@<file>`) and optional `name`, `desc`, `opts`, `tags`, `help`, and `[actions.<sub-id>.conditions]`. Packs cannot declare top-level conditions; host scope comes from the pack ID prefix. Installed pack members materialize flat in the `remote` view as `<pack>/<sub-id>`.
- **`name`** *(optional)*: Short lowercase preferred display name hint (used by the GUI when adding to `main`).
- **`desc`**, **`version`**, **`authors`**, **`license`**, **`help`** *(optional)*: Action metadata and picker help string (command template, `@<file>` relative to the action folder).
- **`notes`** *(optional)*: Free-form multiline notes shown before installing in `commandspace-settings` and on installed remote actions (unlike `desc`, not limited to one line or 40 characters). Keep notes purpose-oriented for non-technical users (behavior and safety, not syntax, keybindings, or dependency details); omit when there is nothing useful to say.
- **`tags`** *(optional)*: Plain lowercase tags used to filter the catalog. Registry tags match `[a-z0-9_/-]+`: `:`, `*`, `!`, quotes, and shell metacharacters are rejected so remote actions can never inject postprocessor triggers (`alias:sudo`, `key:…`) or filter metacharacters. Tag overrides are a local binding concern (see [views](views.md#4-composing-remote-actions)).
- **`opts`** *(optional)*: Allowed remote options are `prompt`/`ii`, `ka`/`keep-alive`, `bg`/`copy`, and `RW` (`ka` and `bg` are mutually exclusive). Local-only (`H`, `NN`) flags are rejected.
- **`[conditions]`** *(optional)*: Dependency declarations — `shell` flavor syntax match, runtime `env` eq/neq matches, `bin` requirements, and advisory `required = false` suggestions. Host applicability (`os`, `arch`, `distro`) comes from the action/pack ID prefix. The schema and per-command evaluation live in [conditions](conditions.md#2-manifest-conditions-conditions).

---

## 3. Validating & Publishing (`commandshell publish`)

Validate a single `action.toml` or action folder (`actions/<id>`):

```sh
commandshell publish [path] [--pr] [--refresh] [--against <path>]...
```

`commandshell publish` verifies that:

1. `action.toml` parses cleanly and its folder name is a valid action ID: a slug optionally prefixed with `<os>,<arch>,<distro>.` host-scope fields.
2. `cmd` is non-empty, and every `@<file>` reference resolves inside the action folder without path traversal. Declare `[conditions] shell = "posix"` (or `fish`/`powershell`/`cmd`) when an inline `cmd` relies on shell-specific syntax; shell-agnostic binary invocations and `@<file>` script entrypoints (which declare their interpreter in a shebang) may omit `shell`.
3. All `opts` are allowed for remote actions and non-conflicting, and every tag is a plain `[a-z0-9_/-]+` tag.
4. `[conditions]` (`shell`, required `bin`/`env` conditions, and optional dependencies) are validated and evaluated against the current host; pack-level conditions are rejected.
5. `version`, when present, must be valid semver. Publishing an older version than the currently published one is rejected: without `--pr` the check uses the cached registry index when available (pass `--refresh` to fetch the live `index.json`), `--against <path>` compares against explicit baseline `action.toml`/action/actions-root/`index.json` paths, and `--pr` additionally compares against `actions/<id>/action.toml` on `upstream/main`. Omitting `version` is likewise rejected when the published action already declares one.

Pass `--pr` to fork/clone `commandspaceorg/actions`, commit `actions/<id>/`, and open a pull request via `gh`.

---

## 4. Browsing, Installing, Updating & Removing

### Browse the Catalog (`commandshell registry`)

```sh
commandshell registry [--tags <patterns>] [--all] [--refresh] [--json]
```

Fetches `index.json` from the configured `registry_url` with `ETag` caching (`cache_dir/registry-index.json`), filtering out actions and packs whose ID host prefix does not match the current machine unless `--all` is passed. For packs, catalog filtering uses the pack ID prefix only and never inspects member conditions; missing binary or env dependencies also never hide actions. `--tags` takes the same comma-separated patterns as `run` (`!` negation, trailing `*` prefix, bare `*` for everything).

### Install an Action (`commandshell download`)

Install by official registry ID (raw URL installs are not supported yet):

```sh
commandshell download <id> [--refresh] [--yes]
```

1. Resolves the action from the registry index, downloads `actions/<id>.zip`, verifies its `sha256`, and extracts the folder (validating the downloaded `action.toml` and its referenced files).
2. Evaluates `[conditions]` (host compatibility, required dependencies, and optional suggestions).
3. Displays the command/script preview and dependency report, then prompts for confirmation (pass `--yes` to install without prompting, warning on any unmet conditions or missing dependencies).
4. Writes the action into `~/.commandshell/remote/manifest.toml` and its files into `~/.commandshell/remote/actions/<id>/`.

Inspect without modifying disk:

```sh
commandshell download <id> --json
```

### Update, Remove & Doctor

```sh
commandshell update [<id>] [--refresh] [--yes]
commandshell remove <id> [--prune]
commandshell doctor [--json]
```

Pass `--prune` to `commandshell remove` to also clean `[[include]] view = "remote"` references to the removed action from local `commandshell.toml` files: the action is dropped from the entry's `action`/`actions` list, and an entry left without actions is removed entirely. Comments, key order and formatting of the file are preserved.

Run `commandshell doctor` to check host compatibility, missing required/optional dependencies, and missing script entrypoints across all installed remote actions, including each `[actions.<sub-id>.conditions]` of an installed pack: a member the host cannot satisfy, or one missing a required binary, is reported under the pack.

After installing, updating, or removing actions, include them in a local view (e.g. `[[include]] view = "remote"`) or bind them via `[actions.<key>] cmd = "@<id>"`, then run:

```sh
commandshell build
```
