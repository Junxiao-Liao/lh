# Memory

Memory is what the model keeps about a project from one session to the next, for example why something was decided or where the tickets are.

## How entries are made

The model writes them itself when it learns something worth keeping. You can also ask:

```text
remember that releases are always cut from a release branch
```

It asks you first in `manual` mode. To remove an entry, tell the model to forget it.

## How entries are used

The title and one line of each entry are part of every request. The model opens an entry when it needs the rest. `/context` shows how much space this takes.

## Where they are

Each entry is a Markdown file in the `memory` folder of the project in the [data directory](../reference/directories.md). Every project has its own.
