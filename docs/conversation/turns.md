# Turns

A turn is everything that happens after one of your messages: the model thinks, uses tools, and answers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/turn-light.webp">
  <img src="../images/turn-dark.webp" alt="A turn with a changed file, a command and the answer">
</picture>

## Tools

| Tool | What it does |
|---|---|
| `read` | Reads a part of a file, or a picture |
| `edit`, `write` | Change or create a file |
| `bash` | Runs a shell command |
| `ask` | Asks you a [question](questions.md) |
| `plan` | Keeps the [plan](plan.md) |
| `memory` | Notes something about the project, see [Memory](memory.md) |
| `subagent` | Hands a task to a [subagent](../work/subagents.md) |
| `skill` | Loads a [skill](../extensions/skills.md) |
| `web_search`, `web_fetch`, `web_read` | Search and read the [web](../extensions/web.md) |

Extensions and [MCP servers](../extensions/mcp.md) add more.

## Seeing more or less

`Ctrl+O` switches between brief and full tool output. `PageUp` and `PageDown` scroll.

## Adding something

Send a message while the turn runs. The model reads it before its next step, so you can correct it without starting over.

To ask something that should not influence the work, use a [side question](side-questions.md).

## Stopping

`Esc` stops the turn. Files that were already changed stay changed.
