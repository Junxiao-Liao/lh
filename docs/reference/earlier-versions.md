# Data of earlier versions

## Before 0.7

Until version 0.6 everything was in `~/.local/share/lh`. The first start of a newer version moves it to the [new directories](directories.md). Nothing is overwritten: an extension, skill, workflow or theme that exists in both places stays in a folder ending in `.replaced`. If something cannot be moved, `lh` names it, stops, and tries again next time.

## .agents

Older versions kept settings and sessions in `.agents/` of the project. When you open such a project, the settings are copied. Sessions are not.

## Memory

`lh` no longer has a project memory. The first start of this version deletes the `memory` folder of every project in the [data directory](directories.md), and with it all saved entries. This cannot be undone. Files in `.agents/memory` of a project stay.

If a folder cannot be deleted, `lh` names it and tries again at the next start. Sessions that used memory still open.

## Deep research

Deep research is now part of [acpc](https://github.com/Junxiao-Liao/acpc). Old reports are kept:

```sh
lh storage reports            # list them
lh storage reports <run id>   # print one
```

`lh storage prune --deep-research` removes them.

## Going back

A database that was opened by a newer version cannot be opened by an older one. `lh` says so and does not change it.
