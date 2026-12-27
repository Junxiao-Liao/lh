# Subagents

A subagent works on one task in a conversation of its own and then reports back. The main conversation stays short, because it only receives the report.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/subagents-light.webp">
  <img src="../images/subagents-dark.webp" alt="Two subagents in the list under the input">
</picture>

## The two kinds

| Name | May |
|---|---|
| `explore` | Read files and run commands that change nothing |
| `general` | Also change files and run other commands |

A subagent cannot start further subagents.

## Starting one

The model does it by itself when it helps. You can also do it:

```text
/subtask explore find every place that splits a command line
```

Without arguments, `/subtask` lets you choose the kind and write the task. The subagent does not see your conversation, so the task has to contain everything it needs.

## Watching and stopping

Running and finished subagents are listed under the input. Press `↓` in an empty input to go there.

| Key | What it does |
|---|---|
| `Enter` | Opens the conversation of the subagent, read-only |
| `x` | Stops it; the model is told |
| `r` | Continues one that failed or was stopped |

`Esc` in the main conversation does not stop background subagents. Quitting `lh` does, and the first `Ctrl+C` says how many are running. A stopped subagent can be continued later: it still has its conversation.

## Model

Subagents use the model of the conversation unless you choose others in `/config`, Models.
