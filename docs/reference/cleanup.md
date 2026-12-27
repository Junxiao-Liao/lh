# Cleanup

Once a day, after opening a session, `lh` removes old data of the project.

## What goes by default

Only saved tool output, the oldest first, while a project has more than 10 GiB of it. Sessions stay.

## Limits for sessions

Set them in `/config`, Storage:

| Setting | Key |
|---|---|
| Sessions | `storage.max_sessions_per_project` |
| Unused for | `storage.max_session_age_days` |
| Total size | `storage.max_project_bytes` |

The oldest go first. A session that is open anywhere is never removed. The sessions of subagents go together with the session that started them.

## Doing it yourself

```sh
lh storage status
lh storage prune --dry-run
lh storage prune
```

| Option of `prune` | What it does |
|---|---|
| `--dry-run` | Only shows what would go |
| `--all-projects` | Covers every project |
| `--caches` | Also empties the cache with the sandbox |
| `--deep-research` | Also removes deep research runs of [earlier versions](earlier-versions.md) |
