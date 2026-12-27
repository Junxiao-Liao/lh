# Choosing a model

`/model` lists the models of all connected providers with the size of their [context window](context-window.md) and their [effort](effort.md) levels. Type to search.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/models-light.webp">
  <img src="../images/models-dark.webp" alt="The list of models">
</picture>

`Ctrl+S` switches between this project and all projects. Changing the model does not stop commands or subagents that are running.

## Models for special work

By default every part of `lh` uses the same model. In `/config` under Models you can choose others:

| Row | Used for |
|---|---|
| Primary | The conversation |
| Reviewer | Judging commands and network access, see [Approval modes](../safety/approval-modes.md) |
| Subagents, Explore, General | [Subagents](../work/subagents.md) |
| Dynamic Workflows | [Workflows](../work/workflows.md) |

A smaller model for `Explore` saves money.

## One run only

```sh
lh exec --model anthropic/claude-sonnet-5 "explain the parser"
```
