# Views

A **view** is a directory of related [actions](actions-overview.md), configuration, and helper scripts. `commandshell` scans your view directories, merges multi-source definitions, checks for name collisions, compiles shell functions and binaries into a flat runtime directory, and exposes everything through `commandshell run`.

---

## 1. Directory Layout & Discovery

`commandshell` loads views from two roots (inspect their paths with `commandshell config path`):

- **`local_dir`**: Your personal views (`~/.commandshell/local/`).
- **`remote_dir`**: Read-only library of atomic actions installed via `commandshell download` (`~/.commandshell/remote/manifest.toml` + `~/.commandshell/remote/actions/<id>/`), exposed as the implicit `remote` view.

Within `local_dir`, any directory containing a `commandshell.toml` file is treated as a view:

```text
local_dir/
├── git@g/
│   ├── commandshell.toml
│   ├── status
│   └── helpers.zshrc
├── langs/
│   ├── commandshell.toml
│   ├── py/                 # subview -> id "langs/py"
│   │   ├── commandshell.toml
│   │   └── venv
│   └── rust/               # subview -> id "langs/rust"
│       └── commandshell.toml
└── group/                  # no commandshell.toml here -> not a view
    └── docker/             # skipped if parent is a view; scanned if parent is not
        └── commandshell.toml
```

- **Direct nesting only**: A view directory directly inside another view becomes a **subview** with ID `parent/child`. Once inside a view directory, subdirectories *without* `commandshell.toml` are not descended into.
- **Hidden directories** (starting with `.`) are skipped during scanning.
- **Main view default**: When `<local_dir>/main/commandshell.toml` does not exist, `commandshell` writes it from the bundled template with starter actions before running the subcommand.

---

## 2. Folder Naming & Options

View directory names follow the pattern:

```text
[prefix]name[@short[@opts]]
```

- **`prefix`** (optional): A single character (`_`, `!`, `=`, `>`, `^`) that applies a default option to every action in the directory. For example, `_utils/` marks all actions inside as `Lib` (`_`) actions. Escape a literal leading prefix with `\` or `'`.
- **`name`** (required): Alphanumeric characters only (`mod_char` — `-`, `_`, `:`, `&` are not allowed in view names because `-` is the namespace separator and `_` marks `Lib` actions).
- **`@short`** (optional): Short alphanumeric alias used instead of the full view ID when generating namespaced commands (e.g. `docker@d/` emits `d-ps` instead of `docker-ps`).
- **`@opts`** (optional): Comma-separated default [action and run options](actions-overview.md#2-options--prefixes) inherited by all actions in this view.

---

## 3. `commandshell.toml`

Every view directory contains a `commandshell.toml` (an empty or comment-only file is valid) carrying the view's metadata, `[envs]`, `[actions.<key>]` declarations, and `[[include]]` entries. The field-by-field reference lives in [the view file reference](commandshell.md).

---

## 4. Composing Remote Actions

Installed remote actions live in the read-only implicit `remote` view (`~/.commandshell/remote/`). The view always exists — it is simply empty while nothing is installed — so an `[[include]] view = "remote"` only dangles when it names actions that are no longer installed. Local views compose them in two ways:

1. **Include (`[[include]] view = "remote"`)**: Pulls remote actions into a view's launcher menu (optionally renamed via `actions = { git-branch-clean = "clean branches", "linecast/weather" = "weather" }`). Installed multi-action packs expose their members flat in `remote` as `<pack>/<sub-id>`, so `[[include]]` treats every remote action uniformly. Script-backed remote actions stay in `data_dir/libexec/` and are never added to `$PATH`.
2. **Local binding (`[actions.<key>] cmd = "@<id>"` or `"@<pack>/<sub-id>"`)**: Adopts a remote action (or pack sub-action) into a local view under `<key>`, allowing overrides for `desc`, `opts`, `help`, and `tags` (omitting `tags` inherits the remote tags, `tags = []` clears them, `tags = [...]` replaces them). Because the action belongs to a local view, applying materializes it into `data_dir/bin/` like any local action.

Run `commandshell list` to inspect the compiled view tree.

---

## 5. Compilation

`commandshell build` scans the view tree into a dialect-keyed cache and materializes `link_dir`, `libexec_dir`, and `source.<dialect>` from it. Use `--no-apply` to stop after writing the cache or `--no-scan` to apply the existing cache. Both steps, the resolved naming scheme, `$${...}` templating, and collision checks are documented in [the compile reference](compile.md).
