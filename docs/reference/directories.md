# Directories

`lh` keeps its data in three directories, and none of it in your project.

| Directory | Contents | Variable |
|---|---|---|
| Data | Settings, keys, sessions, extensions, skills, workflows, themes | `LH_DATA_DIR` |
| Cache | Sandbox and lists of MCP tools; can be deleted | `LH_CACHE_DIR` |
| State | [Log](log.md), crash log, and which commands are running | `LH_STATE_DIR` |

Set a variable to use another place. Without it, `lh` uses the usual one:

| Directory | Linux | macOS | Windows |
|---|---|---|---|
| Data | `~/.local/share/lh` | `~/Library/Application Support/lh` | `%LOCALAPPDATA%\lh\data` |
| Cache | `~/.cache/lh` | `~/Library/Caches/lh` | `%LOCALAPPDATA%\lh\cache` |
| State | `~/.local/state/lh` | `~/Library/Logs/lh` | `%LOCALAPPDATA%\lh\state` |

On Linux, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_STATE_HOME` are respected.

## The data directory

| Path | Contents |
|---|---|
| `auth.db` | Keys and sign-ins |
| `global/` | Settings, extensions, skills, workflows and themes for all projects |
| `projects/<name>-<hash>/` | The same for one project, with its sessions |
| `exports/` | Files written by `/export` |

## Reading the databases

Everything `lh` stores in tables is in SQLite databases:

| Database | Contents |
|---|---|
| `projects/<name>-<hash>/sessions/<session>.db` in the data directory | One session |
| `projects/<name>-<hash>/config.db` and `global/config.db` in the data directory | Settings |
| `auth.db` in the data directory | Keys and sign-ins |
| `logs/log.db` in the state directory | [Log](log.md) |

Any SQLite program can read them while `lh` runs. Open them read-only, so that nothing is changed by mistake:

```sh
sqlite3 -readonly <file>.db ".tables"
```

In other programs, choose read-only or open `file:<path>?mode=ro`. The newest data is in `<file>.db-wal` until `lh` moves it into the database, so do not copy or delete one of these files alone while `lh` runs. A long open transaction of another program makes that file grow.

Only the tables of the log are described and meant for you. The others can change with every version.

## .agents in a project

If a project has a folder `.agents/`, `lh` also reads skills, extensions, workflows and themes from it. It never writes there.

## Long output

Long output of a tool is shortened in the conversation and saved in full with the session. `lh` shows the path. If a command prints more than 256 MiB, only the beginning and the last MiB are saved.
