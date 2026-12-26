# The Picker

`commandshell run <view>` opens an interactive TUI picker with three columns: `name`, `alias`, and `description`. The `description` column starts hidden; press `Ctrl+S` to cycle the visible columns: `name` + `alias` -> `name` only -> all three -> `name` + `alias`.

```sh
commandshell run <view> [--rescan] [--print] [--tags <patterns>] [--shell <zsh|bash|fish|posix>]
```

- `--tags` filters the listed actions by tag; when omitted, `[run] default_tags` in `config.toml` applies (by default `!key:*`, hiding keybound actions). See [the config reference](commandshell.md#run).
- `--shell` (global) picks the dialect whose compiled views are shown and the shell actions run in; it defaults to `default_shell`, then `$SHELL`.
- `--print` dumps the selected action instead of executing it.
- `actions`, `views`, and `themes` are special: they list every action, every view, and every theme respectively.

---

## 1. Views & Navigation

- **View** *(default)*: Lists the actions and included subviews of `<view>`. Selecting a subview opens it and pushes onto the navigation stack.
- **All Actions (`Ctrl+A`)**: Flat view of every invokable local action across all views. The implicit `remote` view is excluded; remote actions appear here only when a local view binds them (`cmd = "@<id>"`).
- **All Views (`Ctrl+E`)**: Lists all views so you can jump directly into any view.
- **History (`Ctrl+Z` / `Ctrl+Shift+Z`)**: Step backward and forward through visited panes.

---

## 2. Keybinds

| Key                         | Action                                                                                               |
| :-------------------------- | :--------------------------------------------------------------------------------------------------- |
| `Enter`                     | Accept: exit the picker and run the selected action (or open a subview), or dump it under `--print`. |
| `Shift+Enter` / `Alt+Enter` | AlternateExecute: open the prompt and flip the lifecycle/foreground behavior, forcing `KeepAlive`.   |
| `Alt+A`                     | Edit or reset the pinned display alias for the selected action.                                      |
| `Ctrl+S`                    | Cycle visible columns: `name` + `alias` -> `name` only -> all three -> `name` + `alias`.             |
| `Alt+H`                     | Open the keybinds/help pager.                                                                        |
| `F1`                        | Open the full guide and keybindings pager (`ShowPreview`).                                           |
| `?`                         | Toggle the action preview pane.                                                                      |
| `Alt+P`                     | Cycle the action preview lens (summary, metadata, usage, source).                                    |
| `Alt+V`                     | Page the selected action's source when inspectable.                                                  |
| `Ctrl+A`                    | Switch to the All-Actions view.                                                                      |
| `Ctrl+E`                    | Switch to the All-Views view.                                                                        |
| `Ctrl+Z` / `Ctrl+Shift+Z`   | Navigate backward / forward in the pane history.                                                     |

Custom keybinds, Matchmaker layout/rendering options, and preview text styles are configured in `mm.toml` in the config directory (locate it with `commandshell config path`; override the directory with `COMMANDSHELL_CONFIG_DIR`). `[matcher]` forwards Matchmaker matcher options; the shipped config sets `case_matching = "ignore"` so matching is case-insensitive even for uppercase queries (display aliases still require exact case). `[preview_styles]` styles both view and action previews using `StyleSetting` entries (`fg`, `bg`, `modifier`). Themes may override the table. `[misc]` sets the path display prefixes: `local_prefix` (default `"@local"`) abbreviates `local_dir` paths and `remote_prefix` (default `"@remote"`) abbreviates `remote_dir` paths; an empty string disables that abbreviation. The prefixes apply to previews and `build` path output. Use `commandshell run themes` to preview and switch themes interactively.

---

## 3. Display Aliases (`aliases.toml`)

Display aliases shown in the picker's `alias` column let you jump to an action in a few keystrokes (exact matches auto-accept; auto-accept is disabled while the `alias` column is hidden). They are separate from shell aliases and are stored per-user in `~/.config/commandshell/aliases.toml`:

```toml
[git]
status = "st"
commit = "ci"
```

- **Editing in the picker**: Press `Alt+A` on any action in a view or the All-Actions view to open the inline input bar.
  - Submit a new string (`Enter`) to pin that trimmed alias in `aliases.toml`.
  - Submit a whitespace-only input (`Space` then `Enter`) to pin an empty alias (`action = ""`), suppressing auto-generated aliases for that action.
  - Submit an empty input (`Enter`) to remove the alias pin and fall back to automatic alias generation.
  - Press `Esc` to cancel without saving.
  - The footer shows `Reset (Enter) · Clear (' ' + Enter) · Cancel (Esc)` while the input is empty; the first hint becomes `Submit (Enter)` once text is entered.
- **Autoprovision & prefix freeness**: Pinned aliases in `aliases.toml` are applied verbatim. Auto-generated aliases and prefix shortening route around non-empty pinned entries so no generated alias can shadow or prefix a pin; an empty pinned alias disables generation for that action.
- **Per-view opt-in**: Set `auto_alias = true` in a view's `commandshell.toml` to enable automatic alias generation for actions without a pinned alias override.
