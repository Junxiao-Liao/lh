# Data of earlier versions

## Before 0.7

Until version 0.6 everything was in `~/.local/share/lh`. The first start of a newer version moves it to the [new directories](directories.md). Nothing is overwritten: an extension, skill, workflow or theme that exists in both places stays in a folder ending in `.replaced`. If something cannot be moved, `lh` names it, stops, and tries again next time.

## .agents

Older versions kept settings, memory and sessions in `.agents/` of the project. When you open such a project, settings and memory are copied. Sessions are not.

## Deep research

Deep research is now part of [acpc](https://github.com/Junxiao-Liao/acpc). Old reports are kept:

```sh
lh storage reports            # list them
lh storage reports <run id>   # print one
```

`lh storage prune --deep-research` removes them.

## Going back

A database that was opened by a newer version cannot be opened by an older one. `lh` says so and does not change it.
