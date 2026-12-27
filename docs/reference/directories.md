# Directories

`lh` keeps its data in three directories, and none of it in your project.

| Variable | Contents |
|---|---|
| `LH_DATA_DIR` | Settings, keys, sessions, memory, extensions, skills, workflows, themes |
| `LH_CACHE_DIR` | Sandbox and lists of MCP tools; can be deleted |
| `LH_STATE_DIR` | Crash log, and which commands are running |

Set a variable to use another place. Without it, `lh` uses the usual one: the XDG directories on Linux, `~/Library` on macOS, and `%LOCALAPPDATA%\lh` on Windows.

## The data directory

| Path | Contents |
|---|---|
| `auth.db` | Keys and sign-ins |
| `global/` | Settings, extensions, skills, workflows and themes for all projects |
| `projects/<name>-<hash>/` | The same for one project, with its sessions and memory |
| `exports/` | Files written by `/export` |

## .agents in a project

If a project has a folder `.agents/`, `lh` also reads skills, extensions, workflows and themes from it. It never writes there.

## Long output

Long output of a tool is shortened in the conversation and saved in full with the session. `lh` shows the path. If a command prints more than 256 MiB, only the beginning and the last MiB are saved.
