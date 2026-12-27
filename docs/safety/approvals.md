# Approvals

An approval is the question `lh` asks before an action that needs your permission. It shows the whole command, the changed lines, or the arguments.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/approval-light.webp">
  <img src="../images/approval-dark.webp" alt="An approval for a command">
</picture>

## Answering

| Answer | What it allows |
|---|---|
| allow once | This action |
| always, this session | The same again, until the session ends |
| always, this project | The same again in this project |
| deny | Nothing; the model is told and looks for another way |

Choose with `←` and `→` or the number, and press `Enter`. `Esc` denies. The `always` answers are not offered in `manual` mode.

If you are typing a message when the approval arrives, your keys keep going into the message. `Esc` takes you to the approval.

## What always remembers

The approval names it:

| Action | Remembered |
|---|---|
| A simple command | Commands that start with the same words, in this folder |
| A command with a pipe, a redirection or a variable | Exactly this command |
| A file | This path |
| A connection | This host |
| An MCP tool | This tool, with any arguments |

## Taking it back

`/config`, Approvals, `Saved permissions` lists everything that was remembered. Select an entry to revoke it.
