# The interactive menu

`commandshell run` opens a searchable menu of every command you have saved. Type part of a name, nickname, or description to filter the list, use the arrow keys to highlight a command, and press `Enter` to run it, or `Alt+Enter` to add input first.

## Running a command

Press **`Enter`** to run the highlighted command and close the menu. To type something extra first, such as a file name or a search term, press **`Shift+Enter`** or **`Alt+Enter`**. A text box opens at the bottom; type your input and press `Enter`.

The author of a command can change how it behaves:

| Kind of command                               | `Enter`                                                | `Shift+Enter`                                  |
| :-------------------------------------------- | :----------------------------------------------------- | :--------------------------------------------- |
| **Regular**                                   | Run, then exit                                         | Ask for input, run, then return                |
| **Asks for input** (marked `>`)               | Ask for input, run, then return                        | Ask for input, run, then exit                  |
| **Copy to clipboard** (marked `bg` or `copy`) | Run in the background, and copies the result when done | Ask for input, run, then exit (waits, no copy) |

## The input box

The input box collects extra text for a command before it runs. The bottom line of the screen shows what `Enter` will do.

| Press    | What happens                                    |
| :------- | :---------------------------------------------- |
| `Enter`  | Run the command with your input                 |
| `Alt+H`  | Show the command's built-in help, if it has any |
| `Alt+V`  | Show the command's code                         |
| `Ctrl+S` | Toggle splitting your input into separate words |

Your typed input stays in the box while you read the help or code.

By default (`split: off`), the command receives your input as a *single argument*. Press **`Ctrl+S`** while typing args to toggle **`split: on`**, which passes your input directly to the shell, which parses it (splitting it into multiple arguments) before handing it off to chosen program. Your choice is persisted per command.

## Using the mouse

- **Right-click a row** to open its action menu (run, edit its nickname or shell-splitting, hide/unhide, or page its help).
- **Double-click a row** to run the highlighted action, like pressing `Enter`.
- **Right-click the side panel** to open its settings.
- Context menus have a search input with a blank line separating it from the choices.

## Previewing a command

Press **`?`** to open a side panel describing the highlighted command, and **`Alt+P`** to flip between its pages:

| Page        | What it shows                                                |
| :---------- | :----------------------------------------------------------- |
| **Summary** | Name, description, and what the command runs                 |
| **Details** | Where it's saved, its settings, and its tags                 |
| **Usage**   | The command's own help text, for commands that include one   |
| **Source**  | The command's code, for commands whose code can be displayed |

`Alt+P` skips pages the highlighted command lacks.

## Personalizing your list

Nicknames and hidden commands let you shape the list around the commands you use. The menu saves these to a local file.

- **Give a command a nickname:** highlight it, press **`Alt+A`**, type a short name, and press `Enter`. Typing that exact nickname later selects the command instantly.
- **Hide a command:** the *Hide* shortcut tucks a command away; it stays saved and can come back later. *Reveal all* in the menu shows them again.

## Folders and other shortcuts

If you have grouped commands into folders (called [views](views.md)), each folder appears in the list next to your commands. Highlight a folder and press `Enter` to open it; back and forward work as in a web browser.

| Press          | What happens                                  |
| :------------- | :-------------------------------------------- |
| `Ctrl+Z`       | Go back                                       |
| `Ctrl+Shift+Z` | Go forward                                    |
| `Ctrl+E`       | All folders                                   |
| `Ctrl+A`       | All commands                                  |
| `Ctrl+S`       | Cycle visible columns (name+alias, name, all) |
| `Alt+H`        | Full list of keyboard shortcuts               |
| `F1`           | Open the full guide and keyboard shortcuts    |

To open straight to a folder, put its name after the command, for example `commandshell run git`. The [picker reference](picker.md) covers more startup options.
