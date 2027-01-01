# Ultracode

Write the word `ultracode` in a message, and the model works on that message with [workflows](workflows.md): it writes scripts that let many subagents understand, change and check the code.

```text
ultracode: find out why the parser is slow and fix it
```

This uses many more tokens and more time than an ordinary message. Use it for large tasks where a thorough result matters more than the cost.

## When it is on

`lh` underlines the word in the input line. Capital letters do not matter. It counts only as a whole word, and not

- between backticks, in a path or in a file name,
- in a [command](../reference/slash-commands.md) such as `/goal`,
- in a long paste that is shown as `[Pasted 42 lines]`.

To use it as an ordinary word, press `Backspace` directly after it. The underline goes away and the word stays. `Ctrl+Z` brings the underline back.

Ultracode holds only for that message and the work that answers it. The next message is an ordinary one again. The model still does small tasks alone, without subagents.

Your message stays unchanged in the transcript, while the copy sent to the model drops each `ultracode` trigger word, its orphaned separator punctuation, and any line that becomes empty after removing it. If you send `ultracode` by itself with no task, the model receives only the ultracode instruction and asks what you want done.

## What stays the same

- The [effort](../models/effort.md) and the model do not change.
- The [approval mode](../safety/approval-modes.md) still counts. You are asked before a workflow runs, unless the mode allows it.
- The [limits of workflows](workflows.md#limits) apply. While one runs, you can [watch and stop it](workflows.md#watching-a-run).

## Switching it off

`/config`, Models, Word ultracode: with `off` it is always an ordinary word.

## Outside the terminal app

In an [editor or another client](../clients/acp.md) the word works too, but it is not underlined there, so use backticks for the ordinary word. It is an ordinary word in clients that do not let `lh` use subagents, such as acpc, and in [`lh exec`](../clients/exec.md).
