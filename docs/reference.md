# Command line, settings and storage

## Commands

| Command | Purpose |
|---|---|
| `lh [-e <path>]... [--no-alt-screen] [<prompt>]` | Start the interactive TUI (optional dev extensions, inline mode, or initial prompt) |
| `lh resume [--last \| <id>] [-e <path>]...` | Open the TUI session picker, or resume the latest / given session |
| `lh exec [options] [<prompt>]` | Run one prompt headlessly (`--model`, `-e`, `--json`, `--jsonl`, `--quiet`, `--session`, `--allow-mutations`; merges piped stdin) |
| `lh login [provider]` | Sign in to a configured provider interactively from the terminal |
| `lh acp [--login]` | Serve the [Agent Client Protocol](https://agentclientprotocol.com/) (v1 and v2) over stdio (or run terminal login with `--login`) |
| `lh sandbox setup [--image <ref>]` | Install the Linux microVM sandbox runtime and cache the guest image (`bundled`; invoked automatically by `install.sh` and `lh update`) |
| `lh storage <status [--all-projects] \| prune [--caches] [--deep-research] [--all-projects] [--dry-run] \| reports [<run id>]>` | Show disk use, remove expired sessions, output and staging files (`--caches` adds the MCP catalog cache and, unless a running `lh` uses it, the sandbox cache; `--deep-research` adds old deep research runs), or read old deep research reports |
| `lh update [--version <tag>] [--check]` | Update `lh` in place for the installed release variant, refresh unmodified official extensions, and ensure sandbox setup on `bundled` |
| `lh uninstall [-y\|--yes] [--purge]` | Remove the `lh` binary (asks whether to also remove user-space files; `--purge`, alias `--remove-data`, removes them) |
| `lh install <source\|official[:name]> [-l]` | Install an extension from git, a local directory, or built-in official extensions (`-l` for project scope); the same source again updates it |
| `lh list` | List installed extensions with their state and source (same as `lh ext list`) |
| `lh remove <name\|source> [-l]` | Remove an installed extension |
| `lh ext <list\|enable\|disable\|config\|mcp\|new\|copy\|sync\|diff\|revert\|verify\|inspect>` | Manage extension enablement, validated config, MCP servers (`add`/`remove`/`enable`/`disable`/`import`/`list`, and `secret` for tokens that HTTP headers refer to as <code>&#123;&#123;secret:name&#125;&#125;</code>), starter scaffolds, overrides, sync (`--official`; an extension that fails is named, the others are still updated), diff, revert, verify, or inspect |
| `lh help [command]` | Show the full help of a command, the same as `--help`; a wrong option shows only the usage lines |

`Ctrl+C` during `lh update`, `lh uninstall`, `lh install`, `lh ext sync` or `lh sandbox setup` stops at the next safe point, says that it was cancelled and exits with code 130; downloaded and staged files of an update or an extension are removed. Once the new binary or an extension is being put in place, that step is finished first, and an update that has already replaced the binary ends successfully.

## Themes

A theme is a TOML file in a `themes` folder with one color per name: `text`, `text-strong`, `text-muted`, `text-faint`, `accent`, `success`, `warning`, `error`, `diff-add`, `diff-remove`, `surface`, `surface-raised`, `border` and `border-focus`. A color that is missing or wrong is named and shown as in the default theme.

## When a provider fails

Network and server errors are retried with increasing delays. If the provider says when to try again, `lh` waits until then and shows the time. A used-up quota, a wrong key or an unknown model ends the turn right away with a message. If a request is too large for the context window, `lh` compacts the conversation and sends it again.

## State and storage

| Location | Contents |
|---|---|
| `<LH_DATA_DIR>/auth.db` | Stored credentials |
| `<LH_DATA_DIR>/global/` | User-wide configuration, extensions, skills, dynamic workflows and themes |
| `<LH_DATA_DIR>/projects/<slug>-<hash16>/` | One project's configuration, memory, sessions and their output, deep research runs of earlier versions, and project-scoped extensions, skills, workflows and themes |
| `<LH_DATA_DIR>/exports/` | Exported transcripts |
| `<LH_CACHE_DIR>` | Sandbox runtime, MCP tool catalogs, and staging files |
| `<LH_STATE_DIR>` | Crash log, and a record of each command or MCP server process while it runs on the host |

The directories default to the platform's own locations (XDG on Linux, `~/Library` on macOS, `%LOCALAPPDATA%\lh` on Windows) and the environment variables above override them.

Long tool output and subagent reports are shortened in the conversation and saved in full with the session; of a command that prints more than 256 MiB, the file has the start, the last MiB, and between them how much is missing. Wherever `lh` names such a file, it shows the absolute path, and the model may read these files of the current project, and the pages that an old deep research run kept, without asking for approval; everything else in these directories still needs it.

Up to version 0.6 all user data lived directly in `~/.local/share/lh`. The first command after an upgrade moves it to the places above: settings, login, extensions, skills, dynamic workflows, themes and the sandbox cache. Nothing that already exists at the new place is overwritten. Extensions, skills, workflows and themes that exist in both places stay behind in a folder ending in `.replaced` next to the old one. If something cannot be moved, `lh` names it, stops, and tries again on the next run. On macOS and Windows this only happens when `LH_DATA_DIR` keeps its default.

An existing `<workspace>/.agents/` is only read: its skills, extensions, dynamic workflows and themes are still discovered. The first time a project is opened, `lh` copies its old `.agents/config.db` (with changes that were still in its write-ahead log) and `.agents/memory/`, and refuses to start with empty settings when that copy fails, so the next start can try again; sessions stored there by earlier versions are not imported, and deep research reports stored there can be read with `lh storage reports`. Older database schemas upgrade in place on open, and a database written by a newer version is refused.

Commands and MCP servers that `lh` started on the host stop when it exits, including when the terminal it prints to is closed or it is asked to terminate. A run started with `nohup` keeps going after its terminal is closed. A process that a finished command left behind with `&` is no longer under the control of `lh`: it keeps running after `lh` exits, unless it still writes to the output of that command. On Linux and macOS a command that is cancelled, times out or outlives `lh` is first asked to exit and is killed after two seconds. If `lh` is killed or crashes instead, the next start of `lh` finds the recorded processes and stops the ones still running.

At most once a day, after it has opened a session, `lh` removes old data from the current project. Sessions are kept unless you set a limit: a number of sessions, a number of days without use, or a size of the project, which removes the oldest output first and then the oldest sessions. Without a size limit only the oldest saved output goes, while the project has more than 10 GiB of it. Subagent and workflow sessions do not count toward the limit: they are kept and removed together with the session that started them, whose age is that of its most recent activity. Sessions in use are skipped, also when they are opened while the cleanup runs. The limits are set in `/config` under Storage, for one project or globally; their keys are `storage.max_sessions_per_project`, `storage.max_session_age_days` and `storage.max_project_bytes`. `lh storage prune` runs the same cleanup on demand; with `--all-projects` it does so for every project, each with its own configured limits, and it leaves a project alone when one of its limits cannot be read. `lh storage status` shows what is using space, and both commands name only what is not zero.

Deep research is now part of `acpc`. The runs of earlier versions of `lh` stay where they are: the cleanup never removes them and does not count their size. `lh storage reports` lists them and prints a report as Markdown, `lh storage status` shows their number, size and directory, and only `lh storage prune --deep-research` removes them, except those a running `lh` uses and those in `.agents/`, which `lh` only reads. Their settings stay in the configuration databases, where they have no effect.
