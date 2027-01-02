# Slash commands

| Command | What it does |
|---|---|
| `/login`, `/connect` | Connect a [provider](../models/providers.md) or edit keys |
| `/logout` | Remove a key or sign-in |
| `/model` | [Choose the model](../models/model.md) |
| `/effort`, `/thinking` | [Choose the effort](../models/effort.md) |
| `/config` | [Settings](settings.md) |
| `/skills` | List the [skills](../extensions/skills.md) |
| `/new` | Start a new [session](../sessions/sessions.md) |
| `/resume`, `/session` | [Open an earlier session](../sessions/resume.md) |
| `/tree` | [Go back](../sessions/tree.md) to an earlier message |
| `/fork`, `/clone` | [Copy the session](../sessions/fork.md) and continue |
| `/plan` | Edit the [plan](../conversation/plan.md) |
| `/goal` | Work until a [goal](../work/goals.md) is reached |
| `/btw` | Ask a [side question](../conversation/side-questions.md) |
| `/compact` | [Summarize](../models/context-window.md#compaction) the older messages |
| `/context` | Show what fills the [context window](../models/context-window.md) |
| `/subtask` | Give a task to a [subagent](../work/subagents.md) |
| `/dynamic-workflow` | Run a [workflow](../work/workflows.md) |
| `/copy` | [Copy](../sessions/export.md) the last answer |
| `/export` | [Save](../sessions/export.md) the session as Markdown |
| `/profile [seconds]` | Record a [CPU profile](log.md#cpu-profiles) of `lh` |
| `/reload` | Load changed extensions and skills, once nothing is running |
| `/help` | Show commands and keys |

`/<name of a skill>` uses that skill.
