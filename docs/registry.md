# Official Actions Repository

The official actions registry ([`commandspaceorg/actions`](https://github.com/commandspaceorg/actions)) is a curated catalog of remote actions built around `commandshell` as a terminal application launcher and command palette.

Browse and install actions with:

```sh
commandshell registry
commandshell download <id>
```

Once installed into `~/.commandshell/remote/`, actions are composed into your local views via `[[include]] view = "remote"` or `[actions.<key>] cmd = "@<id>"` (see [views](views.md#4-composing-remote-actions)).

---

## Catalog Focus

The catalog focuses on quick-launch desktop and terminal utilities rather than project-specific or git-specific workflows:

- **Launcher & Navigation:** Window switching, OS preference panes, application launching, bookmarked files/directories, and clipboard history.
- **Quick Utilities & Lookup:** Terminal calculators, Unicode and emoji pickers, dictionary/translation lookup, man pages, and environment-aware REPLs.
- **Weather, Sky & Maps:** Live terminal weather, radar, maps, and astronomy dashboards without requiring API keys.
- **AI Agents:** Standardized launchers for interactive CLI coding and chat agents (`tags = ["ai", "agent"]`).
- **System & Session Controls:** Process and port management, Bluetooth/audio/media controls, password manager pickers, and SSH/Tailscale host switchers.
- **Games:** Lightweight terminal games (`tags = ["game"]`).

---

## Portability & Conditions

Action and pack IDs carry their host scope as an `<os>,<arch>,<distro>.` prefix (for example `windows.shutdown`, `unix.raijin`, `,,ubuntu.id`). Dependencies and `shell` syntax are declared in `[conditions]` on standalone actions and pack sub-actions (including actions backed by `mm` presets or `fs`). `commandshell registry` hides actions and packs whose ID prefix does not match your host by default, and `commandshell download` / `commandshell doctor` report missing binaries with install hints. See [conditions](conditions.md) and [publishing](publish.md) for the manifest schema.
