# commandshell Themes

This directory contains standalone theme definitions for `commandshell`.

## Theme Architecture

Each theme is a standalone TOML file that serializes and deserializes as a `matchmaker::config::PartialRenderConfig`.

Themes selectively override visual properties of `commandshell` components without hardcoding layout invariants:

- `[ui]`: Container window styles, margins, and outer frame definitions.
- `[query]`: Prompt glyph, query input bar styling, cursor styles, and query frames.
- `[results]`: Results table row styles (`current_style`, `inactive_style`, `inactive_current_style`, `match_style`, `prefix_style`).
- `[header]`: Column header styles and divider frames.
- `[preview]`: Preview panel frames and styling.
- `[footer]`: Footer pane styling.

> **Note**: Themes do not configure the `[status]` section (managed by launcher configuration).

## Authoring Custom Themes

1. Create a new `.toml` file in `~/.config/commandshell/themes/<theme-name>.toml` or in `assets/themes/`.
2. Define the desired visual sections. Colors can be specified as 24-bit hex codes (e.g. `"#ff6363"`) or standard ANSI color names (e.g. `"Cyan"`, `"White"`, `"DarkGray"`).
3. Test your theme interactively using:
   ```sh
   commandshell run themes
   ```
4. Selecting your theme with `Enter` applies it immediately in-process and persists it by updating the `~/.config/commandshell/theme.toml` symlink.
