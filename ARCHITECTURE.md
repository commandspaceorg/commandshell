# `commandshell` Architecture

This document uses a **fractal** structure:

- **Level 0 — System Overview**: What `commandshell` is, its directory layout, and the end-to-end lifecycle in one diagram.
- **Level 1 — Pipeline Lifecycles**: How data transforms across the four primary flows (`scan`, `apply`, `run`, `download`/`publish`).
- **Level 2 — Subsystem Reference**: View-by-view responsibilities, core types, and invariants.
- **Level 3 — Micro-Mechanics**: Grammar rules, templating state machine, trie-based auto-alias solver, and help/execution mechanics.

---

## Level 0 — System Overview

`commandshell` is a hierarchical command organizer, shell compiler, and fuzzy action launcher. It bridges two worlds:

1. **Hierarchical authoring**: Users and packages author actions inside nested view folders (`local_dir` and `remote_dir`) as executable scripts, shell source files (`.zshrc`, `.bashrc`, `.src`), and declarative `commandshell.toml` configs.
2. **Flat execution & TUI launching**:
   - **Compiled Shell / PATH layer (`commandshell apply --shell <dialect>`)**: Flattens actions into a single directory of symlinks/rewritten binaries (`data_dir/bin`) and one concatenated shell init script per dialect (`data_dir/source.<d>`).
   - **Interactive TUI layer (`commandshell run`)**: Loads the dialect's compiled view cache (`cache_dir/views.<d>`) plus user display-alias overrides (`config_dir/aliases.toml`) into a `matchmaker`-powered picker with fullscreen `minus` help paging, an inline argument/alias `InputBar`, and direct execution (`--print` dumps the selection instead).

```
+-----------------------------------------------------------------------------------+
|                               AUTHORING LAYER                                     |
|  ~/.commandshell/remote/<user>/<repo>/              ~/.commandshell/local/                          |
|    ├── commandshell-pkg.toml (package manifest)       └── <mod>@<short>/                   |
|    └── <mod>/                                      ├── commandshell.toml                   |
|          ├── commandshell.toml                              ├── <prefix><bin>@<desc>@<opts>|
|          ├── <executables>                         └── <source>.zshrc / .src      |
|          └── <source>.zshrc / .src                                                |
+-----------------------------------------+-----------------------------------------+
                                          |
                                          |  1. commandshell scan
                                          v
+-----------------------------------------------------------------------------------+
|                             COMPILATION & CACHE LAYER                             |
|  collect_views(local_dir, dialect) + insert_remote_manifest / resolve_remote_refs |
|    -> check_collisions() -> compute_inclusions() -> check_envs() (per dialect)    |
|    -> ~/.cache/commandshell/views.<dialect> (compiled views cache)               |
+-------------------+-------------------------------------------+-------------------+
                    |                                           |
      2. commandshell apply  |                                           |  3. commandshell run <mod>
                    v                                           v
+---------------------------------------+   +---------------------------------------+
|          SHELL / PATH ARTIFACTS       |   |           RUNTIME LAUNCHER            |
|  ~/.local/state/commandshell/                  |   |  ~/.config/commandshell/aliases.toml           |
|    ├── bin/    (symlinks & RW bins)   |   |  ~/.config/commandshell/mm.toml                |
|    └── source.<d> (functions +        |   |    -> RunViews + assign_aliases()   |
|        postprocessor addenda)         |   |    -> Matchmaker TUI + InputBar + Help|
+---------------------------------------+   |    -> ExitCmd::execute / print_dump   |
                                            +---------------------------------------+
```

### Filesystem Layout ([`src/cli/paths.rs`](file:///home/archr/gh/_fzs/commandshell/src/cli/paths.rs), [`src/cli/config.rs`](file:///home/archr/gh/_fzs/commandshell/src/cli/config.rs))

| Logical Path | Default Location              | Purpose                                                                                          |
| :----------- | :---------------------------- | :----------------------------------------------------------------------------------------------- |
| `local_dir`  | `~/.commandshell/local`       | User-authored views and local overrides of remote views                                          |
| `remote_dir` | `~/.commandshell/remote`      | Downloaded third-party / official packages (`<user>/<repo>`)                                     |
| `config_dir` | `~/.config/commandshell`      | `config.toml`, `mm.toml`, `aliases.toml`                                                         |
| `cache_dir`  | `~/.cache/commandshell`       | `views.<d>` (serialized compiled views per dialect, produced by `commandshell scan`)             |
| `data_dir`   | `~/.local/state/commandshell` | `bin/` (flattened executables), `libexec/`, and `source.<d>` (compiled shell script per dialect) |
| `state_dir`  | `~/.local/state/commandshell` | `commandshell.log` / `commandshell.dev.log`                                                      |

---

## Level 1 — Pipeline Lifecycles

### 1.1 Scan Pipeline (`commandshell scan`)

Transforms raw filesystem directories into a validated, merged `Views` graph serialized to `cache_dir/views.<dialect>`, keeping only the source files that dialect receives.

```
handle_scan()
  ├─ 1. collect_views(&cfg.local_dir, dialect, &cfg.postprocessors)
  │     ├─ DFS traversal (find_dirs_with_ancestors)
  │     │    Any folder with `commandshell.toml` is a view; once inside a view tree,
  │     │    only direct child folders containing `commandshell.toml` become subviews (`parent/child`).
  │     ├─ add_view(dir, ancestors)
  │     │    ├─ Parse directory name via `ModDir::from_str` (`[prefix]name[@short[@opts]]`)
  │     │    ├─ scan_dir(): partition files into executables (`is_executable`) and sources whose `source_target(..)` is `scannable_for(dialect)` (`.zshrc`/`.bashrc`/`.src`; `.fish` is not parsed yet)
  │     │    ├─ add_bins(): parse filename (`[prefix]name[@desc[@opts]].ext`) -> `Action` (`StoredPath::Bin`)
  │     │    ├─ add_sources(): state-machine parse `#[...]` attributes, `name() {` function headers, `#[alias]` blocks -> `Action` (`StoredPath::Source`)
  │     │    └─ update_from_config_path(): parse `commandshell.toml` (`ConfigView`) and merge metadata/actions/inclusions
  │
  ├─ 2. views.insert_remote_manifest(remote_dir, remote_manifest)
  │     └─ Ingests installed remote packages; manifest tags are filtered through `tags::is_plain_tag`.
  │
  ├─ 3. views.resolve_remote_refs(remote_dir, remote_manifest)
  │     └─ Binds `cmd = "@<remote-id>"` actions to remote entries; explicit local `tags`
  │        override upstream tags completely, omitted `tags` inherits them.
  │
  ├─ 4. warn_unresolved_postprocessors(&views, dialect, &cfg)
  │     └─ Dry-runs every `#[tags]` postprocessor against `dialect` so marker
  │        mismatches (`key:` on a bin, `alias:` on a multiline block) surface here.
  │
  ├─ 5. views.check_collisions(dialect, &cfg, Some(&cfg.link_dir())) -> CollisionReport
  │     ├─ Validates flattened view prefixes (`short` or `id`), binary names, shell function names,
  │     │    metadata overwrite warnings (`short`/`desc`), `claims_name` aliases (warnings), and `$PATH` shadowing (warnings).
  │
  ├─ 6. views.compute_inclusions()
  │     └─ Expands relative (`./sub`) and `flat = true` inclusions; verifies included
  │        view/action names don't collide with the parent view's own actions.
  │
  ├─ 7. views.check_envs() / check_envs_mut()
  │     └─ Warns on empty env vars (or snapshots current process env when `--save-envs` is passed).
  │
  └─ 8. dump_type(cfg.views_cache_path(dialect), &TomlViews { views })
```

### 1.2 Apply Pipeline (`commandshell apply`)

Materializes `cache_dir/views.<dialect>` into `data_dir/bin/`, `data_dir/libexec/`, and `data_dir/source.<dialect>`.

```
handle_apply()
  ├─ Load compiled views from `cache_dir/views.<dialect>`
  ├─ Clear `data_dir/bin`, clear `data_dir/libexec`, create `data_dir/source.<dialect>`
  └─ views.generate(dialect, data_dir/bin, cfg):
       ├─ write_bins(): for each `StoredPath::Bin` action (excluding `Variant::Cmd` / `Variant::Skip`):
       │    ├─ With `ActionOpt::RW`: rewrite_bin() -> `data_dir/bin/<resolved>` + `chmod +x`
       │    └─ Without `ActionOpt::RW`: symlink(path -> `data_dir/bin/<resolved>`)
       └─ write_source():
            ├─ For each file in `view.sources` (already filtered to this dialect):
            │    └─ rewrite_source() into `source.<dialect>`:
            │         - Renames `<name>() {` -> `<resolved-action-name>() {`
            │         - Elides `#[cmd]` / skipped blocks whole (body lines of emitted functions
            │           still get `$${...}` expansion; nested `helper() {` stay verbatim)
            │         - Expands `$${/action}`, `$${view/action}`, `$${_lib}`, `$${_mod/lib}`
            └─ For each non-`Variant::Skip` action where `ac.addendum_in(dialect)`:
                 └─ resolve_action_postprocessors(...) -> template lines appended
                      (first candidate whose markers all resolve; otherwise warn + emit nothing)
```

### 1.3 Runtime Pipeline (`commandshell run <view>`)

Converts compiled views into TUI-ready run views, runs the Matchmaker picker, and executes the chosen command.

```
handle_run()
  ├─ 1. Load compiled views from `cache_dir/views.<dialect>`
  ├─ 2. retain_tagged(build_filter(cfg.run.patterns(&args.tags))) & RunViews::from(mods, &cfg)
  │     ├─ Filter actions by `Action::is_invokable()`:
  │     │    - Must be `ActionType::Normal`, not `ActionOpt::H`, not `Variant::Skip`
  │     ├─ Materialize inclusions into `RunKind::View` (subview navigation) and `RunKind::Link` (linked action)
  │     └─ assign_aliases(&mut run_view, &alias_map, &overrides):
  │          - Apply pinned user overrides from `~/.config/commandshell/aliases.toml` verbatim
  │          - Auto-generate shortest collision-free prefixes for remaining items via trie solver
  ├─ 3. get_mm_cfg(): load `mm.toml` and merge `default_binds()`
  ├─ 4. start(): initialize `GLOBAL` & `STACK`, attach `help` interrupt handler and `InputBar` overlay
  │     └─ Matchmaker event loop:
  │          - Exact match on column 1 (`alias`) auto-accepts via `sync_handler`
  │          - `Enter` (`RunAction::Accept`):
  │              * `RunKind::View` / `AllView` -> push `RunPane::View(view_id)` onto `STACK` and reload worker items
  │              * `RunKind::Cmd` / `AllCmd` / `Link` -> if `RunOpts::prompt`, open `InputBar`
  │                to collect arguments; otherwise store `ExitCmd` in `GLOBAL` and quit picker
  │          - `Alt-A` (`RunAction::Alias`) -> open `InputBar` to set/clear display alias in `aliases.toml`
  │          - `Ctrl-S` (`RunAction::ToggleColumns`) -> cycle columns: `name` + `alias` -> `name` only -> all three
  │          - `Alt-H` (`RunAction::Help`) -> trigger `Interrupt::Execute` to page keybinds or action help via `minus`
  │          - `Ctrl-Z` / `Ctrl-Shift-Z` -> navigate `STACK` history back/forward
  │          - `Ctrl-A` / `Ctrl-E` -> switch to `RunPane::AllActions` / `RunPane::AllViews`
  └─ 5. Post-exit (`ExitCmd`):
        ├─ default -> `ExitCmd::execute()`: exec/spawn binary or shell command, wiring
        │             background detach (`ExecMode::Background`) or keep-alive
        │             (`ExecMode::KeepAlive`)
        └─ `--print` -> `ExitCmd::print_dump()`: human-readable `view/action/variant/opts/tags/command`
```

### 1.4 Package Download & Publish Pipeline (`commandshell download` / `commandshell publish`)

Validates package manifests (`commandshell-pkg.toml`), system/binary/env/view dependencies, and namespace collisions.

```
handle_download(url, --json)
  ├─ Clone repo (or sparse-checkout official repo folder) into `tempfile::TempDir`
  ├─ Load `commandshell-pkg.toml` + `collect_views(temp_dir)`
  ├─ Compute `InstallPlan` (base vs override views, added actions, dry-merged `CollisionReport`)
  ├─ Compute `DependencyReport` (`system_checks`, `command_checks`, `env_checks`, `view_checks`)
  ├─ If `--json`: serialize `{ plan, dependencies }` to stdout and exit
  ├─ Abort on hard errors (`CollisionReport::has_errors()` or `DependencyReport::has_hard_failures()`)
  └─ Interactive `cliclack` flow (`src/remote/prompts.rs`):
       ├─ Show install plan summary & confirm
       ├─ Loop on soft dependency failures (display suggested install commands, prompt to retry)
       └─ Copy package into `remote_dir/<user>/<repo>` (preserving executable permissions, skipping `.git`)
```

---

## Level 2 — Subsystem Reference

```
src/
├── main.rs            Entrypoint, Config load (process-global), bog + env_logger setup
├── lib.rs             Crate module root
├── cli/               Clap CLI definitions, Config structs, XDG paths, subcommand handlers
├── scan/              Filesystem traversal, directory/binary filename parsers, shell source parser
├── compile/           Core IR (`Id`, `View`, `Views`, `Action`, `Inclusion`, `opts`, `check`)
├── rewrite/           Source/bin rewriters (`$${...}`), artifact generation, postprocessor templates
├── shell/             `Dialect` (quote, init snippet), `ShellKind`/`Shell`/`ShellCmd` (`--shell`/`default_shell`/`$SHELL` resolution), source routing, shell invocation
├── tags.rs            Tag parsing/canonicalization and tag-filter construction
├── alias/             Word splitter/hyphenator, trie prefix solver, `aliases.toml` overrides
├── run/               Matchmaker TUI state, run-view conversion, `InputBar`, help resolution
├── pager.rs           Fullscreen `minus` pager integration over stderr / `/dev/tty`
├── execute/           Process execution (`exec`/spawn, BG/keepalive)
├── remote/            Registry index fetch (ETag cache), sha256-verified downloads, `ActionManifest`/`RemoteManifest`, `ConditionResult` findings, `DownloadCheckReport`, `cliclack` prompts
├── conditions.rs      Exact/prefix tag filters (`FiltersOr`) for `os`, `distro`, `arch`, `host`, `kernel`, plus `bin`, `env` presence and `ENV=val` evaluation
├── system/            Lazy `HOST_INFO` (`sysinfo`) and `which` lookup
├── errors/            Typed error enums (`CompileError`, `ScanReport`, `ConfigError`, etc.) & char classes
└── utils/             `{key}` template substitution and unescaped-comma splitting
```

### 2.1 Core Compilation IR (`src/compile/`)

- **[`Id`](file:///home/archr/gh/_fzs/commandshell/src/compile/id.rs)**: Newtype around `String` storing canonical internal view paths separated by `/` (`INTERNAL_VIEW_SEP`, e.g., `"langs/py"`). Its `Display` implementation replaces `/` with `-` (`VIEW_SEP`, e.g., `"langs-py"`).
- **[`View`](file:///home/archr/gh/_fzs/commandshell/src/compile/views.rs)** (keyed by `&Id` in `Views(IdHashMap<View>)`):
  - `id: Id`, `short: String` (short view prefix for output naming), `desc: String`, `ab: String` (abstract)
  - `actions: Actions` (`IdHashMap<Action>` keyed by `&ActionKey`)
  - `inclusions: Inclusions` (`HashMap<Id, Inclusion>`)
  - `paths: Vec<PathBuf>` (all directories contributing to this view)
  - `sources: Vec<PathBuf>` (source files discovered across `paths`, already filtered to the scanned dialect)
  - `settings: ViewSettings` (`auto_alias: Option<bool>`)
  - `envs: HashMap<String, String>`, `keys: Keybinds`
- **[`ActionKey(ActionType, String)`](file:///home/archr/gh/_fzs/commandshell/src/compile/actions.rs)**:
  - `ActionType::Normal` vs `ActionType::Lib` (serialized to TOML with a leading `_` for `Lib`, escaping literal leading `_`/`-`/`*` on `Normal` with `\`).
- **[`Action`](file:///home/archr/gh/_fzs/commandshell/src/compile/actions.rs)**:
  - `id: ActionKey`
  - `path: StoredPath` (`Bin(PathBuf)` or `Source(PathBuf)`)
  - `variant: Variant`:
    - `Variant::None`: standard binary executable or shell function (`fn() { ... }`).
    - `Variant::Cmd(String)`: inline command string (from `commandshell.toml` `cmd = "..."` or a `#[cmd]` block in source). Never emitted as a shell function or binary file; executed directly by `commandshell run`.
    - `Variant::Alias(String)`: shell `alias name="..."` parsed from an `#[alias]` block in a source file.
    - `Variant::Skip`: placeholder created when an action's `#[cond]: ...` evaluates to false, preventing `commandshell.toml` metadata overrides for that action from failing with "unknown action" while keeping the action hidden and un-emitted.
  - `opts: ActionOpts` (`H`, `NN`, `RW`) and `run: RunOpts` (`prompt: bool`, `exec_mode: ExecMode`).
  - `tags: Vec<String>` (plain tags plus canonicalized postprocessor tags such as `alias:gs`)
    and `tags_explicit: bool` (whether a local binding overrode remote tags).
  - `help: HelpSource` (`None`, `Command(String)`, `File(PathBuf)`).

### 2.2 Runtime IR (`src/run/`)

- **[`RunViews(IdHashMap<RunView>)`](file:///home/archr/gh/_fzs/commandshell/src/run/conversion.rs)**: Runtime projection of the tag-filtered compiled views for the active dialect.
- **[`RunItem`](file:///home/archr/gh/_fzs/commandshell/src/run/conversion.rs)**: The 3-column row indexed by Nucleo (`[name, alias, desc]`):
  - `RunKind::Cmd(Cmd)`: Direct action belonging to the current run view.
  - `RunKind::Link(Link { target_view, target_action })`: Action included from another view via `[[include]]`.
  - `RunKind::View { target }`: Included subview entry; accepting it navigates the picker into `target`.
  - `RunKind::AllCmd { parent, cmd }`: Flattened action entry shown in the global `Ctrl-A` (`RunPane::AllActions`) view.
  - `RunKind::AllView { num_actions }`: View entry shown in the global `Ctrl-E` (`RunPane::AllViews`) view.
- **Thread-Local State ([`src/run/globals.rs`](file:///home/archr/gh/_fzs/commandshell/src/run/globals.rs))**:
  - `GLOBAL`: Holds `VIEWS: Option<RunViews>` (single source of truth for runtime views/actions), `PRINT: Cell<bool>` (whether the run dumps instead of executing), and `RENDER_TX`.
  - `STACK`: Browser-style history stack of `RunPane` (`View(String)` storing the view ID, `AllActions`, `AllViews`) supporting `Back` (`Ctrl-Z`) and `Forward` (`Ctrl-Shift-Z`).
  - `STORE`: Type-keyed thread-local `HashMap<TypeId, Box<dyn Any>>` used for one-shot handoffs between Matchmaker callbacks (`PendingInput` / `PendingAlias` for `InputBar`, `help::Request` for pager interrupts, `Result<ExitCmd, RunError>` on exit).

---

## Level 3 — Micro-Mechanics

### 3.1 Naming & Prefix Grammar ([`src/scan/parse.rs`](file:///home/archr/gh/_fzs/commandshell/src/scan/parse.rs), [`src/errors/is_allowed.rs`](file:///home/archr/gh/_fzs/commandshell/src/errors/is_allowed.rs))

| Artifact            | Grammar                               | Character Constraints                                                                                                     |
| :------------------ | :------------------------------------ | :------------------------------------------------------------------------------------------------------------------------ |
| **View Dir**        | `[prefix]name[@short[@opts]]`         | `name` and `short`: `mod_char` (alphanumeric only, no `-` or `_`).                                                        |
| **Binary File**     | `[prefix]name[@desc[@opts]][.ext]`    | `name`: `name_char` (any char except `\`, `/`, `?`). Unescaped `.` terminates `name` or `opts` as file extension.         |
| **Source File**     | `[prefix]filename.{zshrc,bashrc,src}` | Leading prefix on the source filename applies to all actions parsed from that file.                                       |
| **Source Function** | `<indent><name>() {`                  | `name`: `shell_name_char` (no whitespace, `()$@#;{}'\"`, `\`, `/`, `?`); the indent column of the header scopes its body. |

#### Single-Character Prefixes

|   Prefix   | Flag Set          | Effect                                                                                             |
| :--------: | :---------------- | :------------------------------------------------------------------------------------------------- |
|    `_`     | `ActionType::Lib` | Internal helper action; resolved name is prefixed with `_` (`_<mod>-<action>`) and hidden from TUI |
|    `!`     | `ActionOpt::RW`   | Rewrite `$${...}` templates inside this executable before copying to `data_dir/bin`                |
|    `=`     | `ActionOpt::NN`   | No namespace: resolved name is `<action>` instead of `<mod>-<action>`                              |
|    `>`     | `RunOpts::prompt` | Interactive input: prompt for arguments in the picker's `InputBar`                                 |
|    `^`     | `ActionOpt::H`    | Hidden from the TUI picker (still compiled to `bin`/`source`)                                      |
| `\` or `'` | *(escape)*        | Escapes a literal leading character so it is not treated as a prefix                               |

### 3.2 Source Attribute State Machine ([`src/scan/parse_source.rs`](file:///home/archr/gh/_fzs/commandshell/src/scan/parse_source.rs))

Source files (`.zshrc`, `.bashrc`, `.src`) are scanned line-by-line with `ParseSourceState`:

- Attributes (`#[desc]: ...`, `#: ...`, `#[help]: ...`, `#[tags]: ...`, `#[opts]: ...`, `#[cond]: ...`) accumulate into a `PartialAction` and transition state from `None` $\to$ `Fun` (or `Cmd` if `#[cmd]`, or `Alias` if `#[alias]`). A dangling `#[opts]:` is reported like every other attribute.
- When a `<name>() {` line is encountered (with the opening function's indent remembered so nested `helper() {` lines stay in the body):
  - In `Fun` / `None` state: registers a `Variant::None` shell function action (unless `skip` was set by a failed `#[cond]:`).
  - In `Cmd` state: enters `CmdBlock`, capturing lines until the matching indentation closing `}` and registering `Variant::Cmd(body)` (or `Variant::Skip` if `skip`).
- In `Alias` / `AliasBlock` state: parses consecutive `alias foo="bar"` lines into `Variant::Alias("foo")` actions until a blank or non-alias line ends the block.

### 3.3 Template Rewriter (`$${...}`) ([`src/rewrite/sources.rs`](file:///home/archr/gh/_fzs/commandshell/src/rewrite/sources.rs))

During `commandshell apply`, `rewrite_source` (source files) and `rewrite_bin` (`ActionOpt::RW` executables) process their inputs line-by-line; only the source grammar renames function headers.

1. **Inline `Cmd` / `Skip` Block Elision**: If a `name() {` declaration resolves via `try_resolve_action_fun` to `None` (because the action is `Variant::Cmd` or `Variant::Skip`), the header's indent column is recorded and all lines up to and including the matching `}` at that exact column are dropped.
2. **Function Header Rewriting**: If `name() {` resolves to `Some(resolved_name)`, replaces `name` with `resolved_name`.
3. **`$${...}` Substitution**:
   - `$${/action}` $\to$ current view's normal action (`m.try_resolve_action`).
   - `$${_action}` $\to$ current view's lib action (`ActionKey::new_lib(action)`).
   - `$${view/action}` $\to$ normal action in `view` (`views.get_by_name(view)` where `-` maps to `/`).
   - `$${_mod/action}` $\to$ lib action in `mod`.
   - When `cfg.apply.resolve_bin_paths` is `true` (default), references to `StoredPath::Bin` actions expand to their full `data_dir/bin/<resolved>` path; `StoredPath::Source` functions expand to their resolved function name.

### 3.4 Action Help Resolution & Paging ([`src/run/help.rs`](file:///home/archr/gh/_fzs/commandshell/src/run/help.rs), [`src/run/source.rs`](file:///home/archr/gh/_fzs/commandshell/src/run/source.rs), [`src/pager.rs`](file:///home/archr/gh/_fzs/commandshell/src/pager.rs))

Pressing `Alt-H` triggers Matchmaker's `Interrupt::Execute` with `HELP_DISCRIMINANT`, temporarily leaving the TUI alternate screen so `minus` can page over `stderr` or `/dev/tty`:

- Outside `InputBar`: pages the resolved keybindings table.
- Inside `InputBar` (while collecting arguments for a `RunOpts::prompt` action): resolves `Cmd::help` (`HelpSource`):
  - `HelpSource::None`: no usage page (`None` is the default and inherits help from a bound remote action).
  - `HelpSource::Command(template)`: substitutes `{}` with the action's command/resolved name and runs it via `build_shell_command` (which sources `data_dir/source.<dialect>` and prepends `data_dir/bin` to `PATH`).
  - `HelpSource::File(path)`: reads the file text and pages it. Relative paths are resolved against the declaring file (source file, config directory, or remote action directory).

### 3.5 Auto-Alias Trie Solver ([`src/alias/mod.rs`](file:///home/archr/gh/_fzs/commandshell/src/alias/mod.rs), [`src/alias/trie.rs`](file:///home/archr/gh/_fzs/commandshell/src/alias/trie.rs))

Why aliases matter at runtime: [`sync_handler`](file:///home/archr/gh/_fzs/commandshell/src/run/handlers.rs#L5-L16) checks `worker.exact_column_match("alias")` on every `Synced`/`Resynced` event. Because column 1 is configured with `ColumnOptions::Optional | ColumnOptions::OrUseDefault` ([`start.rs:44`](file:///home/archr/gh/_fzs/commandshell/src/run/start.rs#L44)), typing an exact alias in the default query bar immediately fires `accept()` without pressing `Enter`—**provided no alias is a prefix of another alias**.

To guarantee prefix-freeness:

1. **Pinned User Overrides** (`~/.config/commandshell/aliases.toml`): Applied directly to `ra.alias` and added to `to_avoid`.
2. **Word Splitting & Hyphenation** ([`src/alias/split.rs`](file:///home/archr/gh/_fzs/commandshell/src/alias/split.rs)): Splits action names on `_`, `-`, camelCase (`fooBar` $\to$ `foo`, `Bar`), acronym boundaries (`HIThere` $\to$ `HI`, `There`), and digit boundaries (`foo42` $\to$ `foo`, `42`), then further splits words $>5$ chars into syllables via `hypher`.
3. **Round-Robin Interleaving** (`round_robin_sequences`): Interleaves characters across split segments (`["ab", "cd"]` $\to$ `"acbd"`) so multi-word actions produce intuitive mnemonics (`git-checkout` $\to$ `["git", "check", "out"]` $\to$ `gcoh...`).
4. **Prefix Conflict Pruning & Trie Minimal Prefix** (`solve_prefix_lengths`): Inserts candidate sequences and `avoid` strings into a `Trie`, computing the minimum prefix length for each candidate that visits a unique trie node not touched by any other candidate or `avoid` entry.
5. **Greedy Shared-Prefix Shortening** (`shorten_prefixes`): Iteratively strips common prefixes shared by $\ge 2$ generated aliases when doing so maximizes total characters removed without introducing a prefix conflict, either among the generated aliases or against a pinned override.
