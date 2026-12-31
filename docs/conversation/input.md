# The input line

Type a task at the bottom of the screen and press `Enter`.

| Key | What it does |
|---|---|
| `Enter` | Send |
| `Shift+Enter`, `Alt+Enter` | New line |
| `↑` on the first row, `↓` on the last | Messages you sent earlier in this session |
| `Ctrl+C` | Stop the turn, or clear the input; twice to quit |

## Naming a file

Type `@` and a part of its name, then choose it from the list. Hidden files and files ignored by git are found too.

`lh` inserts the path, not the content. The model opens the file when it needs it.

## Ultracode

The word `ultracode` in a message lets the model use many subagents for it, see [Ultracode](../work/ultracode.md). `lh` underlines the word; `Backspace` directly after it makes it an ordinary word.

## Commands

Type `/` to see the [commands](../reference/slash-commands.md), such as `/model` or `/goal`.

If a command does not exist or cannot run now, its text comes back into the input line. A message that begins with a path, such as `/etc/hosts is wrong`, is sent as a message.
