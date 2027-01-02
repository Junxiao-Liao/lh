# Scripts

`lh exec` runs one prompt without the terminal app and prints the answer. Use it in scripts and in CI.

```sh
lh exec "explain the parser"
git diff | lh exec "review this change"
```

Piped text is added to the prompt.

## Permissions

`lh exec` never asks. What would need an approval is denied, so by default it only reads. With `--allow-mutations` it may change files, run commands and call MCP tools in the project, if the reviewer model agrees.

## Goals

If the prompt asks to keep going until something is reached, the model can set a [goal](../work/goals.md). `lh exec` then runs turn after turn and ends when the goal is reached, blocked or paused by its limits.

## Long commands

A command is stopped after 5 minutes unless the model gives it more time, see [Background commands](../work/background-commands.md#moving-one-there).

## Options

| Option | What it does |
|---|---|
| `--model <provider/model>` | Uses another model |
| `--session <id>` | Continues a session |
| `--json` | Prints one JSON object with the result |
| `--jsonl` | Prints every event as a line of JSON |
| `-q`, `--quiet` | Does not list tool calls on stderr |
| `-e <folder>` | Loads an extension for this run |
| `--cpu-profile <seconds>` | Records a [CPU profile](../reference/log.md#cpu-profiles) of `lh` |

With `--jsonl`, a [workflow](../work/workflows.md) prints a `dynamic_workflow` line when it starts, enters a phase or ends, and a `dynamic_workflow_agent` line when one of its subagents is queued, starts or ends.

The word [ultracode](../work/ultracode.md) has no special meaning here.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | A provider, a tool or `lh` failed |
| 2 | Wrong options or settings, or no usable model |
| 3 | Something was denied because it needs an approval |
| 4 | Interrupted |
