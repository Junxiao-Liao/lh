# Getting started

## Install

Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

Windows, with PowerShell 7 or newer:

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

To update later, run `lh update`. To remove it, run `lh uninstall`.

## Start

Run `lh` in your project folder. The first time, it opens a setup screen: connect a provider, choose a model, then select `Start chatting`. You can change these later with `/login`, `/model`, `/effort` and `/config`.

Type a task and press `Enter`. Type `@` to insert a file path and `/` to see the commands. `Esc` stops the current turn.

## Keys

| Key | What it does |
|---|---|
| `Enter` | Send; while a turn runs, the message steers it |
| `Esc` | Stop the turn, or close what is open |
| `Esc` `Esc` | Open the conversation tree to go back to an earlier message |
| `Tab`, `Shift+Tab` | Switch tabs |
| `↑` `↓` | Move in a list, or go through the messages you sent |
| `←` `→` | Switch panes or change a value |
| `Down` in an empty input | Select running commands and subagents |

`/help` lists all keys.

## Approvals

Approvals and questions open above the input. Choose with the arrow keys or a digit, then answer with `Enter` or a click. Anything else you type goes into the input; press `Esc` to get back to the approval. An approval shows the whole command, diff, task or arguments, and names what an `always` choice remembers: the first words of a simple command, or exactly this command when it has a pipe, a redirection, a variable or the like; `/config` (Approvals) lists what is remembered and revokes it. `manual` mode asks every time and remembers nothing. All modes are described in [Approvals and sandbox](approvals-and-sandbox.md).
