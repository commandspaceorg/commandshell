# Compilation & Materialization

`commandshell build` separates discovery from materialization: scanning resolves the whole view tree into a dialect-keyed cache, and applying writes the runtime files from that cache. Resolved naming, `$${...}` templating, and namespace checks all happen along that pipeline.

```sh
commandshell build                    # scan + apply
commandshell build --no-apply         # scan only, write the cache
commandshell build --no-scan          # apply the existing cache
```

---

## 1. Scanning (`commandshell build`)

Scanning loads `remote/manifest.toml`, scans `local_dir`, resolves `[actions.<key>] cmd = "@<id>"` bindings, expands `[[include]]` entries, resolves environment variables, runs collision checks, and writes the compiled state to `<cache_dir>/views.<dialect>`. Pass `--shell <zsh|bash|fish|posix>` to choose the dialect (it defaults to `default_shell`, then `$SHELL`; each dialect keeps its own cache), `--no-apply` to skip materialization after writing the cache, `--dry` to preview without writing files, `--save-envs` to persist resolved environment values into the cache, and `--allow-overrides` to let duplicate action declarations overwrite earlier ones instead of erroring.

## 2. Applying (`commandshell build`)

Applying reads the compiled cache for the selected dialect and materializes runtime files into `data_dir` (`~/.local/state/commandshell` by default):

- **`link_dir` (`data_dir/bin`)**: Symlinks executable local actions (or writes rewritten copies for `RW` actions) as `<prefix>-<action>`, or `<action>` under `NN`.
- **`libexec_dir` (`data_dir/libexec`)**: Materializes script-backed actions from the implicit `remote` view (symlinked or rewritten for `RW`, never added to `$PATH`).
- **`source.<dialect>` (`data_dir/source.zsh` etc.)**: Concatenates all non-skipped shell functions and `#[alias]` definitions from the dialect's source files, followed by [postprocessor](postprocessors.md) addenda (`alias:`, `key:`).

Pass `--no-scan` (`commandshell build --no-scan`) to skip scanning and apply the existing cache directly.

Add the following to your shell startup (e.g. `~/.zshrc`) to put `link_dir` on `PATH` and load `source.<dialect>`:

```zsh
eval "$(commandshell init)"
```

---

## 3. Resolved Naming

Actions are namespaced using `-` as the fixed separator:

| Case                                     | Emitted Name    |
| :--------------------------------------- | :-------------- |
| Normal action in `git` (no `short`)      | `git-status`    |
| Normal action in `git@g` (`short = "g"`) | `g-status`      |
| Subview `langs/py` (`short = ""`)        | `langs-py-venv` |
| `Lib` action (`_helper`) in `git@g`      | `_g-helper`     |
| Action with `NN` / `=` (`no-namespace`)  | `status`        |

Launcher-only actions (`#[cmd]` or `cmd = "..."` without a backing file, and skipped `#[cond]` blocks) are **never** emitted to `link_dir` or `source.<dialect>`.

---

## 4. Templating

Inside shell source files (`.zshrc` / `.bashrc` / `.src`) and executables marked with `RW` (`!` prefix, or auto-detected via `#!/usr/bin/env zsh` / `bash`), you can reference other actions portably without hardcoding view `short` names:

| Template          | Resolves To                                                       |
| :---------------- | :---------------------------------------------------------------- |
| `$${/action}`     | Action `action` in the current view.                              |
| `$${_action}`     | `Lib` action `_action` in the current view.                       |
| `$${mod/action}`  | Action `action` in view `mod` (use `/` for subviews, e.g. `a/b`). |
| `$${_mod/action}` | `Lib` action `_action` in view `mod`.                             |

Every `$${...}` template in an emitted function body is expanded at `commandshell build` time; `\$${...}` emits a literal `$${...}`, and `\\$${...}` emits a literal `\` followed by the resolved template. When a template resolves to an executable (`StoredPath::Bin`), `apply.resolve_bin_paths` (default `true`) expands it to `<link_dir>/<resolved_name>` instead of `<resolved_name>`. With `compile.skip_after_hash` (default `false`) template substitution only skips lines starting with `#`; enabling it also skips unquoted, unescaped `#` inline comments.

---

## 5. Collision Checks

During `build` and `publish`, `commandshell` validates the flattened namespace and reports conflicts.

Two views resolving to the same namespace prefix (`short` or `id`), two emitted binaries resolving to the same name in `link_dir`, or two shell functions resolving to the same name — or a shell function shadowing an emitted binary — are **hard errors** that abort `build` and block `download`. Overwritten `short` or `desc` metadata across multiple configs of the same view, a [claimed postprocessor name](postprocessors.md#4-name-collisions) clashing with another claimed name, a shell function, or a binary (only processors that resolve cleanly for the active dialect are checked), and an `NN` (`no-namespace`) action shadowing a binary elsewhere on `PATH` are **warnings**.
