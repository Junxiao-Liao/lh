# Skills

A skill is a text with instructions for one kind of task, such as "how we write a changelog". The model sees the name and one line of each skill, and loads the whole text when it fits the task.

## Using one yourself

```text
/changelog for version 0.8.0
```

Type `/` and the name of the skill. What you write after it is added to the instructions. `/skills` lists all of them.

## Writing one

A skill is a folder with a file `SKILL.md`. The folder has the name of the skill.

```markdown
---
name: changelog
description: Write the changelog of a release.
---

Read the commits since the last tag. Group them by what users notice.
```

Put the folder here:

| For | Folder |
|---|---|
| All projects | `global/skills` in the [data directory](../reference/directories.md), or `~/.agents/skills` |
| One project | `.agents/skills` in the project |

`/reload` finds new skills. If two have the same name, the one of the project is used.
