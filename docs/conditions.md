# Conditions

An action can be scoped to the machines it makes sense on, and declare its binary and environment requirements. Conditions are declared either as `#[cond]:` on a source-file action or as `[conditions]` in a registry `action.toml`; both feed the same predicate evaluation, though they are stored and reported by different types (see §4).

---

## 1. Source Conditions (`#[cond]:`)

`#[cond]:` is one of the [source attributes](shell.md#3-source-attributes), next to `#[desc]`, `#[opts]`, and `#[tags]`; its tokens are whitespace-separated. `#[conds]:` is accepted as an alias, and a token that is neither a known field nor a `KEY=value` pair is a hard parse error.

| Token                                         | Holds when                                                                                   |
| :-------------------------------------------- | :------------------------------------------------------------------------------------------- |
| `os:`, `distro:`, `arch:`, `kernel:`, `host:` | The machine's value matches the pattern list.                                                |
| `shell:`                                      | The resolved shell's flavor (`posix`, `fish`, `powershell`, `cmd`) matches the pattern list. |
| `bin:<name>[\|<name>…][,<name>…]`             | Every comma-separated group has at least one binary resolving on `PATH`.                     |
| `<KEY>=<value>`                               | The variable equals the value exactly.                                                       |
| `<KEY>!=<value>`                              | The variable does not equal the value exactly (unset counts as empty).                       |

Patterns are comma-separated and OR'd within a token, `!` inside the value negates it, a trailing `*` is a prefix match, and everything else is literal — no glob or escape syntax. `bin:` comma entries are AND'd, while `|` OR's alternatives within one entry (`|` binds tighter than `,`), so `bin:bat|cat,git` requires `git` and either `bat` or `cat`. Negation lives inside the value only, so `os:!linux` negates while `!os:linux` is a parse error. `shell:` matches shell flavors rather than dialect names: `zsh`, `bash`, `sh`, `dash`, and `ksh` all read as `posix`, so `shell:posix` is how a POSIX-compatible action stays shell-agnostic. Source `KEY=value` and `KEY!=value` tokens are exact string matches; inequality treats an unset variable as the empty string, matching `not_equals` in registry manifests. There is no `env:<KEY>` presence form.

Static tokens (`os`, `distro`, `arch`, `kernel`, `host`, `shell`, `bin`) are evaluated at scan time: an unsatisfied static condition skips emitting the action. Env tokens (`KEY=value`, `KEY!=value`) are stored on the action and evaluated at runtime; an action whose env condition fails is omitted from the picker/launcher.

```zsh
#[cond]: os:linux,macos bin:git,jq
#[cond]: bin:bat|cat
#[cond]: KEY=value
#[cond]: distro:!Arch
```

---

## 2. Manifest Conditions (`[conditions]`)

Remote actions declare host applicability in their **ID prefix** (the pack ID for packs), not in `[conditions]`. A prefix is up to three comma-separated positional fields before the final `.slug` segment, so `,,ubuntu.id` selects only Ubuntu (empty fields are allowed and unused positions may be omitted):

```text
<os>,<arch>,<distro>.<slug>
```

- **os** (position 0): static tokens `linux`, `macos`, `windows`, or `unix` (non-Windows)
- **arch** (position 1): arbitrary token compared case-insensitively against the host architecture from [`sysinfo::System::cpu_arch`](https://docs.rs/sysinfo/latest/sysinfo/struct.System.html#method.cpu_arch); see the upstream docs for supported values
- **distro** (position 2): arbitrary token compared case-insensitively, without normalization, against the host distro name from [`sysinfo::System::name`](https://docs.rs/sysinfo/latest/sysinfo/struct.System.html#method.name)
- **slug** (last segment after the final dot): `[a-z0-9][a-z0-9-]*`

Examples: `windows.shutdown`, `unix.raijin`, `linux,x86_64.packages`, `,,ubuntu.id`. Pack sub-action IDs are plain slugs (no host prefix). Host scope on a pack ID applies to the whole pack; the catalog filters packs solely by that prefix and never inspects member conditions. A pack cannot declare top-level `[conditions]`; declare conditions on each `[actions.<sub-id>]`.

The remaining `[conditions]` fields apply to standalone actions and pack sub-actions:

**Shell condition**: `shell` is a comma-separated pattern of shell flavors (`posix`, `fish`, `powershell`, `cmd`) that the inline command is written for. It describes command syntax, not machine scope.

**Binary dependencies** are `bin` entries. `required = true` (the default) reports a missing binary as a missing requirement (`MissingRequired`); `required = false` is advisory (`MissingOptional`).

**Env conditions** are `KEY = "value"`, `KEY = { equals = "value" }`, or `KEY = { not_equals = "value" }`. `equals` and `not_equals` are mutually exclusive and one is required; there is no presence-only env condition. Inequality treats an unset variable as the empty string, so `not_equals = "true"` passes when the variable is unset. Env conditions are evaluated at runtime and reported in `env_checks` at install time; an unmet `required = true` env condition is `MissingRequired` and blocks installation, while `required = false` is advisory (`MissingOptional`).

| Field   | Form                                                                                               |
| :------ | :------------------------------------------------------------------------------------------------- |
| `shell` | `"posix[,fish…]"` — literal flavors only; required for an inline `cmd`                             |
| `bin`   | `"git"`, or `{ name, install, notes, min_version, required }`                                      |
| `env`   | `"value"`, `{ equals = "value", notes, required }`, or `{ not_equals = "value", notes, required }` |

A bare string and a table are both accepted for `bin` and `env` entries; `install` also answers to `install_cmd`. `notes` clarifies a dependency or requirement. `install` is a free-form missing-binary hint (a command or a URL). `min_version` is accepted and preserved in the manifest but is not compared against the installed binary; when a `bin` entry uses `|` alternatives, `min_version` must contain the same number of `|`-separated entries. Manifests are `deny_unknown_fields`.

---

## 3. Evaluation

Each category keeps its own verdict, and each command surfaces that verdict differently:

| Step                  | Local `#[cond]:`          | ID Prefix Host Scope (`os`, `arch`, `distro`)   | `shell` Condition        | Env Conditions (`KEY=value` / `KEY!=value`, manifest `env`) | Hard Binary Dependencies (`bin`, `required = true`) |
| :-------------------- | :------------------------ | :---------------------------------------------- | :----------------------- | :---------------------------------------------------------- | :-------------------------------------------------- |
| `scan`                | Skip static; keep env     | Skip action/pack if prefix mismatches           | Evaluated                | Stored on action; not skipped                               | Ignored                                             |
| `run` (run views)     | Env mismatch omits action | —                                               | —                        | Mismatch omits action (silent)                              | —                                                   |
| `registry`            | —                         | Hide unless `--all` (packs by pack prefix only) | Not filtered             | Not filtered                                                | Listed (not filtered)                               |
| `download` / `update` | —                         | —                                               | Warning                  | Required: blocks install; optional: advisory                | Warning + hint + recheck prompt                     |
| `publish`             | —                         | Validated                                       | Evaluated & reported     | Evaluated & reported                                        | Evaluated & reported                                |
| `doctor`              | —                         | —                                               | Reported as incompatible | Reported in `env_checks`                                    | Reported as missing requirement                     |

A manifest evaluation yields a `DependencyReport` bucketed into `system_checks`, `command_checks`, and `env_checks`, where every entry is a `ConditionResult`: `Passed`, `Incompatible` for a `shell` mismatch, `MissingRequired` with an optional install hint, or `MissingOptional`. Env checks use `MissingRequired` when `required = true` and `MissingOptional` otherwise.

---

## 4. Types

`Condition` (`src/conditions.rs`) is a compile-time predicate: `Host { kind: HostKind, filters: FiltersOr, pattern }` (`HostKind` is `Os`, `Distro`, `Arch`, `Kernel`, `Host`, or `Shell`) or `Bin(String)`. Its `evaluate()` resolves it against probed host info, `PATH`, and the shell flavor. `Conditions` holds the static `#[cond]:` predicates, and `ParsedConditions { conditions, env }` is the parse result.

Env predicates are separate runtime types: `EnvCondition::{Equals { key, value }, NotEquals { key, value }}` and `EnvConditions(Vec<EnvCondition>)`. They compare `std::env::var(key).unwrap_or_default()`, so unset and empty are equivalent; `EnvConditions::satisfied()` checks all predicates.

`HostScope` and `OS_TOKENS` (`src/conditions.rs`) parse and match action/pack ID prefixes; `validate_action_id`/`is_host_compatible_id` (`src/remote/manifest.rs`) enforce and evaluate the grammar. `ActionConditions` (`src/remote/manifest.rs`) is the on-disk `[conditions]` shape: `shell`, `Vec<BinCondition>`, and `BTreeMap<String, EnvConditionSpec>`. `EnvConditionSpec`/`EnvSpec` carry `equals`/`not_equals` plus `notes` and `required`; validation rejects entries with neither or both of `equals`/`not_equals`. `ActionConditions` converts once into normalized `BinRequirement` and `EnvRequirement { condition, notes, required }` values; manifest DTOs live in `src/remote/serde.rs` and stay separate from runtime/cache types. Compiled `Action`/`Cmd` store only `env_conditions` for runtime evaluation at `commandshell run` startup.
