CommandShell is a command launcher. That means it takes a set of [actions](#actions), lists them for you to pick one from, and executes the chosen one.

An action, being either an executable or a shell script, can do pretty much anything -- from opening files to building code, opening applications, switching windows, changing wallpapers, taking notes, making backups, and querying AI. Unfortunately, CommandShell cannot claim credit for any of that: all those capabilities are all due to flexibility offered by modern computers and the shell. CommandShell simply adds a bit of organization around collections of actions (a.k.a. **Modules**) to make it easy for you to use them, and to add new ones to your workflow:

- Access *any* action in 2-3 key presses on average.
- Share and download new actions from the community marketplace.
- Decorate your actions with additional capabilities to fit your workflow such as shell aliases, keybinds, or running them in the background.
- Share your configuration across all your machines, with support for selectively showing or hiding actions based on system information.
- Previews to remind you precisely what each action is for and how you can use it.
- An optional autocompletion system for actions with arguments -- or alternatively, decorate your action with `>` to collect its arguments in the picker's input bar.

And best of all, it takes only 5 minutes to get started!

> [!NOTE]
> If you have your own collection of shell scripts, Makefiles, just recipes, etc. -- CommandShell can work with those too!

# Installation

```sh
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/Squirreljetpack/commandshell/main/install.sh | sh
```

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/Squirreljetpack/commandshell/releases/latest/download/commandshell-installer.ps1 | iex"
```

##### Homebrew

```sh
brew install Squirreljetpack/tap/commandshell
```

##### npm

```sh
npm install -g @squirreljetpack/commandshell
```

##### Cargo

```sh
cargo install commandshell
```

# Views

A **View** is just a collection of actions. Once defined, you can display it by invoking `commandshell run <view>`. (Views were previously called modules.)

// image

To gather them, CommandShell scans your folders: `local_dir` and `remote_dir`[^10]. For now, we'll just focus on `local_dir`:

```shell
# -- local_dir --

view1@v
    action1
    source1.zshrc
    commandshell.toml

langs
    action1
    action2
    commandshell.toml
    py
        action1
        commandshell.toml
    npm
        action2
        commandshell.toml

text
    module1
        action3
        commandshell.toml
        subfolder
            non_view
                commandshell.toml
```

[^10]: run `commandshell config dump` to see their values

To be explicit:

- Any folder containing commandshell.toml is treated as a view.
- Modules may be nested, but only directly:
  - If a view is a direct descendent of another view, this view is added as a [subview](#subview) of the first.[^20]
  - Otherwise, it is ignored.
- A view can be added to from multiple locations[^30]:
  - The configuration and actions from each location is merged into the final Module.
  - Conflicts (in action names, certain configuration values, etc.) will throw errors.
- The view name is taken from the folder name.
  - An optional `short` name can be specified after `@`: see the next section for details.

[^20]: This is mainly for flexibility in organization and otherwise has little impact -- you can pretend it's a regular view for now.

[^30]: This is mainly useful for extending views from other sources.

Within a view folder, CommandShell looks for actions in the following places:

- Executables
- Source files
- Config

### Actions (Executable)

Actions are parsed from filenames of **executables** following the pattern: `(prefix)name@desc@opts.ext`.

- prefix: a shorthand to add a single opt ([see](#prefix)).
- name: The name of the action (Cannot contain parenthesis).
- desc: The action's description. This is delimited by @.
- [opts](#opts): These are comma delimited.

Only the name is required. Here are some alternate forms:

- `name`
- `name@desc`
- `=name_with_prefix.ext`
- `name@desc@.ext`
- `name_with_\._period.ext`
- `name_without_desc_with_\@_and_opts@@H,NN.sh`

After running `commandshell build`, all actions are either symlinked or [rewritten](#templating) into `data_dir` (optimizing lookup time), namespaced under their view as `view-action`.

- If the view has a `short` name specified (as in `view@v/`), it is used instead: `v-action`.
- If the action has the `NN`/`no-namespace` flag (or equivalently, the `=` prefix), the view is omitted: `action`.
- The extension is omitted[^35].

[^35]: It can be preserved by escaping: `python_script\.py`

### Actions (Source files)

Another source of actions are source files: `.zshrc` (zsh), `.bashrc` (bash), and `.src` (shared by zsh, bash, and other POSIX-family shells). These are commonly known as [shell initialization files](https://en.wikipedia.org/wiki/Unix_shell#Configuration_files) (You can skip this part if you don't plan on writing actions using shell script).

When you run `commandshell build --shell <dialect>`, CommandShell scans out all the actions from these files, applies any available [replacements](#templating), and then finally concatenates the contents of each into one generated file for that shell to source (`source.<dialect>`), optimizing shell startup times.

Here is an example of an action defined in such a source file:

```shell
#[tags]: git, a:st, key:^G
name() {
    # body
}
```

Function headers are ordinary shell syntax, so the file is valid shell script before `commandshell` touches it. Helper functions declared inside a body stay part of that body; file-scope helpers use a leading `_` and compile as `Lib` actions.

To attach additional attributes to these actions, the declaration can be preceded with *attributes*. The following is an example with almost all supported attributes:

```shell
#[help]: which {}
#[tags]: a:n, key:^E^E
#[cond]: os:linux host:host1,host2
#[opts]: H, no-namespace
#: a multiline
#: description
name() {
    body
}
```

A tag containing `:` names a shell postprocessor: `a:st` (or `alias:st`) emits `alias st='<resolved>'`, and `key:^G` binds the function as a shell widget in the dialects it is generated for. More information available [here](docs/postprocessors.md).

# Config (commandshell.toml)

# Templating

# Additional

### Source files

- Aliases
- Templating
-

### Prefix

Supported:

- `_`: Lib
- `!`: Rewrite templates
- `=`: NoNamespace
- `>`: Prompt
- `^`: Hidden

The prefix can be escaped with `'` or `\`.

# Shell setup

```sh
eval "$(commandshell init)"   # PATH + source.<dialect> for $SHELL
```

Pass the global `--shell zsh|bash|fish|posix` (or set `default_shell` in `config.toml`) to target a shell other than `$SHELL`. Cache and generated files are dialect-keyed (`views.<d>`, `source.<d>`), so multiple shells coexist.

# Picking actions

```sh
commandshell run <view> [--tags <patterns>] [--print] [--shell <dialect>]
```

`--tags` filters the picker (`!` negates, trailing `*` is a prefix); without it, `[run] default_tags` applies. `--print` dumps the selected action instead of running it. See [the tag filter](docs/commandshell.md#run) and [the postprocessor schema](docs/postprocessors.md).
