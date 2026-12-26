# Postprocessors

A **postprocessor** turns a tag on an action into shell code: a tag containing `:` is a *trigger*, `<trigger>:<value>`, naming a `[postprocessors.<name>]` entry in `config.toml`. At `commandshell build` time that entry appends an addendum to `source.<dialect>`.

```zsh
#[tags]: git, a:gst, key:^G
status() {
    git status -sb "$@"
}
```

Once the function is compiled to `g-status`, `a:gst` contributes `alias gst='g-status'` and `key:^G` contributes the `zle -N` / `bindkey` pair.

---

## 1. Tag Triggers

`#[tags]:` and `tags = [...]` in `commandshell.toml` share one tag store per action. A tag without `:` is a **plain tag** — it must match `[a-z0-9_/-]+` (`git`, `vcs/clean`) and only takes part in filtering. A tag with `:` is a postprocessor trigger and splits into `<trigger>:<value>` at scan time; the trigger must be a `[postprocessors.<name>]` key or one of its `aliases`, and anything else (`foo:bar`) is a hard scan error. Values are kept verbatim (case included) and must be non-empty; a `claims_name` processor additionally requires a usable shell name, so the bundled `alias` accepts alphanumerics plus `_ ! % , @ . -` and rejects anything else at scan time.

Triggers canonicalize on their processor name, so `a:gs` is stored as `alias:gs` and filtering by `a:*` or `alias:*` behaves identically. Commas inside a `#[tags]:` value may be escaped (`\,`); every other backslash is preserved, so `key:\C-e` survives verbatim.

Remote tags never carry triggers: registry manifests filter out everything outside `[a-z0-9_/-]+`, so an inherited tag set cannot inject `alias:` or `key:` (see [publishing](publish.md#2-actiontoml-reference)).

---

## 2. Bundled Processors

The bundled `config.toml` ships `alias` (with `a` as its alias and `claims_name`) and `key`. `alias:gst` emits `alias gst='<resolved>'` for a shell function, an emitted binary, or a single-line `cmd = "..."` action, whichever the action is. `key:` instead binds the action's generated shell function as a widget:

```toml
[postprocessors.key]
zsh = { once = "zle -N {dialect_fn:q}", each = "bindkey {value:q} {dialect_fn:q}" }
```

| Dialect | Emitted for each `key:<value>`                                  | Key notation examples |
| :------ | :-------------------------------------------------------------- | :-------------------- |
| `zsh`   | `zle -N '<fn>'` once, then `bindkey '<value>' '<fn>'` per key   | `^E`, `^E^E`, `^[[A`  |
| `bash`  | `bind -x "\"<value>\": <fn>"` per key                           | `\C-e`, `\e[A`        |
| `fish`  | `bind <value> '<fn>'` per key (unquoted, so `ctrl-e` works too) | `\ce`, `ctrl-e`       |
| `posix` | nothing (no `posix` rules declared)                             | —                     |

Key values are **not** translated: write the notation of the dialect you generate for.

`key:` only resolves for functions in a dialect-specific file (`.zshrc`, `.bashrc`, `.fish`). On a `.src` function, an emitted binary, or a `cmd = "..."` action the `{dialect_fn}` marker cannot resolve; the processor logs a warning at scan time and emits nothing at all for that action (no stray `zle -N`), so adding `key:` there is ineffective rather than harmful. `#[cmd]` blocks are otherwise omitted from `source.<dialect>` and `link_dir` but still match templates — `{cmd}` resolves only for single-line bodies, and multiline bodies warn and skip.

### Raw ZLE widgets

`zle -N <fn>` registers the generated function as a zsh widget, so entering the action from its keybind runs it inside ZLE. It is the function author's responsibility to behave like a widget:

```zsh
#[tags]: key:^G
status() {
    if zle; then
        zle -I            # clear the pending display
        git status -sb > /dev/tty
        zle reset-prompt  # redraw the prompt with the results
    else
        git status -sb
    fi
}
```

---

## 3. Configuration (`[postprocessors.<name>]`)

Omitting `[postprocessors]` entirely keeps the bundled `alias` and `key`; declaring any `[postprocessors.<name>]` replaces the section wholesale, so copy those two entries in alongside your own (e.g. abbrs or abbreviations):

```toml
[postprocessors.alias]
aliases = ["a"] # `a:gs` canonicalizes to `alias:gs`
claims_name = true # values become shell names and take part in collision checks
zsh = ["alias {value}={fn:q}", "alias {value}={bin:q}", "alias {value}={cmd:q}"]
bash = [
  "alias {value}={fn:q}",
  "alias {value}={bin:q}",
  "alias {value}={cmd:q}",
]
posix = [
  "alias {value}={fn:q}",
  "alias {value}={bin:q}",
  "alias {value}={cmd:q}",
]
fish = [
  "alias {value} {fn:q}",
  "alias {value} {bin:q}",
  "alias {value} {cmd:q}",
]

[postprocessors.key]
zsh = { once = "zle -N {dialect_fn:q}", each = "bindkey {value:q} {dialect_fn:q}" }
bash = 'bind -x "\"{value}\": {dialect_fn}"'
fish = "bind {value} {dialect_fn:q}"
```

A dialect entry is either a single template string (`zsh = "…"`), a `{ once = "…", each = "…" }` table, or an ordered list of candidate templates. `once` is emitted at most once per action, then `each` for every matching tag value. An absent dialect entry means the processor emits nothing for that dialect, silently.

Templates are literal text plus `{marker}` placeholders; a marker with `:q` is single-quoted for the target dialect:

| Marker         | Applies to                                                                  | Expands to                  |
| :------------- | :-------------------------------------------------------------------------- | :-------------------------- |
| `{value}`      | any action                                                                  | the tag value               |
| `{dialect_fn}` | a function in a dialect-specific source file (`.zshrc`, `.bashrc`, `.fish`) | the generated function name |
| `{fn}`         | a function in any source file (`.zshrc`, `.bashrc`, `.src`)                 | the generated function name |
| `{bin}`        | a non-remote emitted binary                                                 | the emitted binary name     |
| `{cmd}`        | a single-line `cmd = "…"` action                                            | the command text            |

Unknown markers (e.g. `{typo}`) are rejected when the config is validated.

Candidates are tried in order and the first one whose markers **all** resolve for the action wins; it then emits its `once` (at most once) followed by `each` for every matching tag value. If no candidate resolves — `alias:` on a multiline `#[cmd]` block, `key:` on a `.src` function or a `cmd` action — a warning is logged at scan time naming the action, processor, and unsatisfied markers, and nothing is emitted for that processor on that action.

---

## 4. Name Collisions

A `claims_name` processor's values become shell names, so they join the namespace checks: a value colliding with another claimed name, a shell function, or an emitted binary is reported as a warning (see [collision checks](compile.md#5-collision-checks)).
