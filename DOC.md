## Views

A **view** is a collection of actions.

The simplest example is a folder `my_view`

1. Stored in your root view folder
2. Containing an empty `commandshell.toml`

Its actions are just the executable files stored in it.

## Actions

An **action** is any kind of command which commandshell can run. It can be defined in two ways: by an executable file, or a shell function. Its metadata is specified through its file or function name by a simple scheme: `name@description@options`[^1].

Note that the description can be closed with an unescaped `@`. The remainder can be used to specify an extension (i.e. `name@description@.py`) and/or [options](#options).

[^1]: The allowed characters for the name and description are pretty flexible, while the [options](#options) are a fixed set of flags.

The most basic function commandshell performs is that of organizing your executables. For performance, your computer prefers that all your binaries be stored with a flat structure (i.e. in `/bin`), but as humans, we naturally tend to organize things by chunking them. So, commandshell will take your actions stored hierarchically, i.e. as `explain/command`, and join them into a single folder - for the previous action, the resulting name is simply `explain-command`. With a [short name](#aliases) of `e` for the explain view, the resulting name becomes `e-command`.

> [!NOTE]
> If you have autocomplete for your shell, you may find this pattern helpful to keeping a larger collections of workflows, as you can now select from the set of actions under the "tag" you want by autocompleting from the view name, rather than having to specify a larger fragment of the unique name, risking misrecollection and typos in the process.
>
> Although of course, commandshell comes with its own interface designed for the purpose.

> [!NOTE]
> Within actions which are shell functions or files marked with the [Template opt](#template), you can refer to other actions by the pattern `$${my_mod/do_something}`. When [compiling](#compilation), these patterns will be replaced by the actual name of the module.
> For actions in the same module, the module name can be ommitted: `$${/sibling_action}`.

Actions have several variants and modifiers which affect their behavior.

### Lib

**Lib**-type actions are internal to the module. They aren't meant to be called directly, rather, they usually serve as helper functions for actions.

Since shell scripts don't have imports,
commandshell saves them to your `PATH` under a different naming scheme to prevent confusion: simply module name is prefixed with `_`.

> [!NOTE]
> In templated files, the lib-type actions from your module are available through the replacement pattern `$${_my_internal_action}` -- just prefix the name with `_`.
>
> Since libs are meant to be internal, you cannot access the libs of another module through templating -- neither `$${_other/action}` nor `$${other/_action}` will work. The first because modules names cannot begin with `_`. And the second, although valid, would refer to a public action (i.e. an executable `\_action` in `other`).

### Modifiers

**[Options](#options)** affect how the action is processed by commandshell.

For example, the Hidden ([H](#Hidden)) opt excludes an action from commandshell's selection interface.

Another common one is NoNamespace ([NN](#NoNamespace)). It stores the action as its name directly on your path, instead of being prefixed by its module's name.

Options can be specified in three ways:

1. As a comma separated list after the description: `name@description@H,NN`. [^3]
2. With one of the supported [prefixes](#prefixes)
3. By specifying it on the parent module in one of the two above ways

For example, all actions contained in the `_find` folder are automatically lib-type actions of the `find` module.

[^3]: The extension comes after the options.

## Inclusions

## commandshell.toml

pub struct ConfigView {
pub short: Option<String>,
pub desc: Option<String>,
#[serde(rename = "abstract")]
pub ab: Option<String>,
pub actions: HashMap<ActionKey, ConfigAction>,
#[serde(deserialize_with = "deserialize_inclusions")]
#[serde(default)]
pub include: Vec<(String, Inclusion)>,
pub envs: Option<HashMap<String, String>>,
pub keys: Option<Keybinds>,
pub settings: ConfigSettings,
}

## Further

### Aliases

### Compilation

## Options

## Prefixes

Some common options can also be specified through a prefix on the file/function name:

| Prefix | Option      |
| ------ | ----------- |
| `_`    | lib-type    |
| `!`    | Template    |
| `=`    | NoNamespace |
| `>`    | Prompt      |
| `^`    | Hidden      |

##### Template

By default, this includes shell scripts

##### Hidden

##### NoNamespace

##### CMD

Exclusive with:

- arguments in the definition body
- '>'

### Nested Modules

## Selection
