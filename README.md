# lh

`lh` is a lightweight harness — a fast [Rust](https://www.rust-lang.org/) terminal agent with [Lua](https://www.lua.org/) extensions, an MCP client, durable subagents, an optional Linux microVM sandbox, and an [ACP](https://agentclientprotocol.com/) server mode.

## Core specialties

- **State outside the workspace**: configuration, sessions, memory and caches live in the OS user directories, so `lh` never writes into a project's `.agents/` (see [State and storage](#state-and-storage))
- **Lua extensions ([mlua](https://github.com/mlua-rs/mlua))**: model providers (Anthropic, OpenAI, Gemini, OpenRouter, or custom), MCP, web fetch, and web search are inspectable, overridable extensions with schema-validated config and secrets that toggle individually and hot-reload with `/reload`
- **MCP client**: the `mcp` extension connects stdio and Streamable HTTP servers, managed in `/config` (Extensions, `mcp`) or with `lh ext mcp`, and adds nothing to a request until a server is enabled. The model then sees a short catalog, looks up tool schemas with `mcp_search` (a server that cannot be reached is named in the result and does not hide the others), calls tools with `mcp_call`, and can combine several calls in a sandboxed Lua script with `mcp_run`; every call passes the approval gate. A server runs from its first use until the session ends, unless an idle timeout is set. A server that stopped is started again on the next call, with growing pauses while it keeps failing; a call that was lost on the way is repeated only when the server marks the tool as read-only
- **Web tools**: `web_fetch` and `web_search` (DuckDuckGo) are on by default. Alternative backends are off until enabled: search (`search_searxng`, `search_openserp`, `search_ddgs`), fetch (`fetch_trafilatura`, `fetch_scrapling`, `fetch_crawl4ai`, `fetch_firecrawl`), and both (`web_searxncrawl`, `web_searcharvester`)
- **Durable subagents**: child agents can be spawned, resumed, cancelled and inspected; a resumed child continues its own stored conversation, background children keep running when the parent turn is interrupted, and the model learns how to resume a child that failed or was stopped, including by closing the session
- **Optional Linux microVM sandbox**: isolate shell commands inside a [microsandbox](https://github.com/microsandbox/microsandbox) microVM (`bundled` build) with `lh` state kept outside the guest, no host credentials, and mediated egress. When the workspace contains the data, configuration, state or cache directory of `lh`, as the home directory does, those directories are empty and read-only in the guest, where `sudo` and Docker then do not work; a workspace inside one of them is refused
- **[ACP](https://agentclientprotocol.com/) server mode**: serve Agent Client Protocol (v1 and v2) over stdio via `lh acp` so editors and multi-harness clients can drive `lh`
- **Built in [Rust](https://www.rust-lang.org/)**: [Ratatui](https://ratatui.rs/) TUI + [Turso](https://turso.tech/) embedded SQLite ([Toasty](https://github.com/tokio-rs/toasty)) with branching history (`/tree`) and Lua dynamic workflows (`/dynamic-workflow`)

## Architecture conventions

- User-facing UI, CLI, and error text lives in domain-split `locales/en/<domain>.en.toml` files behind per-module string-key constants rather than inline Rust copy.
- Model-facing prompts and tool descriptions live in readable embedded files under `lh-core/prompts/` (`*.md` and `tools/*.toml`), keeping prompt prose reviewable and cache-stable.
- `Cargo.toml`, `clippy.toml`, `rustfmt.toml`, and `e2e/tests/code_rules.rs` enforce strict formatting, panic-safety, complexity, acyclic `lh-core` layering, storage/transaction boundaries, and disk-safety write allowlists across all workspace crates.

## Install

POSIX:

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

Windows (PowerShell 7+):

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

Both installer scripts and non-TUI CLI commands (`update`, `uninstall`, `sandbox setup`, `install`, `remove`, `ext sync`) render live progress/status bars on interactive terminals; `install` and `ext sync` show a plain line there, so that git can ask for a password.

### Update or uninstall

```sh
lh update
lh uninstall
```

## Slash commands (`/`)

| Command | Description |
|---|---|
| `/login [text]`, `/connect` | Connect providers, add custom API providers interactively, or manage keys; the text is what to search for |
| `/logout [text]` | Remove a saved API key or sign-in |
| `/model [text]` | Choose the model and its effort for this project or globally (`Ctrl+S`); the text is a provider or what to search for |
| `/effort`, `/thinking` | Choose the effort: how much the model reasons before it answers |
| `/config` | Settings by page: models and API format, approvals, editing, extensions, theme, storage limits. `Ctrl+S` chooses whether changes apply to this project or to all of them; the settings of an extension are saved when you leave them |
| `/new` | Start a new session. While something runs, `/new`, `/resume` and `/fork` need a second `Enter`, which stops it |
| `/resume [id]`, `/session [id]` | Open the session picker, or open a session by id; resumes replace the active session in place (single-session TUI, no tabs) |
| `/tree` (`Esc Esc`) | Inspect conversation branches and agent steps to rewind or edit without touching workspace files |
| `/fork`, `/clone` | Aliases: copy the full conversation tree (preserving the active leaf) into a new independent session, titled `copy: …`, and continue there without touching workspace files |
| `/plan` | Edit the session plan checklist |
| `/goal <what to reach>` | Work on its own, turn after turn, until the goal is reached or the model needs you. Messages you send meanwhile steer it, and `Esc` pauses it. `/goal` shows how it stands; `/goal pause`, `/goal resume [note]` and `/goal clear` control it. It pauses by itself after 64 turns or 3 turns without progress (`/config`, Models), when a turn fails and when the session is closed |
| `/btw <question>` | Ask a side question without interrupting the turn, also while a command runs |
| `/compact [instructions]` | Summarize the older messages now, or when the running turn ends; the latest ones stay as they are. `lh` does it by itself when the context window fills up, also in the middle of a turn and before a message that would not fit. For a model whose provider names no window, `compaction.fallback_context_window` counts (`/config`, Models) |
| `/context` | Show how full the context window is and what fills it |
| `/copy` | Copy the last assistant message |
| `/export` | Export the session transcript as a Markdown file under `<LH_DATA_DIR>/exports/` by default |
| `/subtask [agent] [task]` | Delegate a task to a subagent |
| `/dynamic-workflow` | Run a deterministic [Lua](https://www.lua.org/) dynamic workflow over child sessions |
| `/reload` | Reload extensions, providers, skills, and extension config keys live; waits for a running turn, background command, subagent, side question or compaction to finish |
| `/skills` | Search the skills of the project, your own and the built-in ones; `Enter` puts one into the input line |
| `/<skill-name> [args]` | Invoke a skill directly from the composer or over ACP, appending arguments to the expanded prompt (`Tab` prefills) |
| `/help` | Show the read-only command and keybinding reference |

There is no `/setup` command: an unconfigured interactive launch opens the setup automatically, and later changes belong in `/config`, `/login`, `/model`, and `/effort`.

Approvals and questions open above the composer. The arrow keys or a digit choose, and only `Enter` or a click answers; anything else you type goes to the composer, and `Esc` leaves the draft to answer. An approval shows the whole command, diff, task or arguments, and names what an `always` choice remembers: the first words of a simple command, or exactly this command when it has a pipe, a redirection, a variable or the like; `/config` (Approvals) lists what is remembered and revokes it. The `manual` mode asks every time and remembers nothing.

Running background commands and subagents are listed below the composer, and finished subagents are counted there. Press `Down`, or click `tasks`, to see and select all of them. A title that is cut off, and why a subagent failed, stands in up to two lines below; `Enter` shows a command's output, which follows its end while the command runs, or opens a subagent's conversation read-only, with the whole reason (`Esc` goes back), `x` stops a running command or subagent, and the model is told, and `r` resumes a failed or interrupted one. Quitting stops what is still running, so the first `Ctrl+C` says how many there are.

A message that starts with a path or a file name, such as `/etc/hosts`, is sent like any other. A command that does not exist or cannot run comes back into the input line with its text. `↑` on the first line and `↓` on the last one go through the messages of the session, also after it was reopened.

Changing the model or its provider keeps running background commands and subagents.

A theme is a TOML file in a `themes` folder with one color per name: `text`, `text-strong`, `text-muted`, `text-faint`, `accent`, `success`, `warning`, `error`, `diff-add`, `diff-remove`, `surface`, `surface-raised`, `border` and `border-focus`. A color that is missing or wrong is named and shown as in the default theme.

In the composer, `@` searches hidden and gitignored workspace files as well as ordinary files, then inserts a literal `@path` citation without expanding file contents.

In `/config`, extension changes made while work is running are saved at once and take effect when that work finishes, so nothing is interrupted. The `mcp` extension's settings also list the MCP servers, where servers can be added, edited, switched off and removed; changing a global server while the scope is `project` saves a copy for that project. Leaving an extension's settings, also with `Ctrl+C`, saves the valid edits and reports the others; only an extension you are just turning on stays off while a required field is missing or invalid. Project values override global values. A saved setting that this version of `lh` does not know or cannot read stops nothing: it is named at the start and ignored, and an unreadable approval mode, list of allowed hosts or `subagents.general.enabled` counts as the strictest value. `subagents.general.enabled` remains a raw configuration key rather than a setup toggle.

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

## CLI commands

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
| `lh ext <list\|enable\|disable\|config\|mcp\|new\|copy\|sync\|diff\|revert\|verify\|inspect>` | Manage extension enablement, validated config, MCP servers (`add`/`remove`/`enable`/`disable`/`import`/`list`, and `secret` for tokens that HTTP headers refer to as `{{secret:name}}`), starter scaffolds, overrides, sync (`--official`; an extension that fails is named, the others are still updated), diff, revert, verify, or inspect |
| `lh help [command]` | Show the full help of a command, the same as `--help`; a wrong option shows only the usage lines |

`Ctrl+C` during `lh update`, `lh uninstall`, `lh install`, `lh ext sync` or `lh sandbox setup` stops at the next safe point, says that it was cancelled and exits with code 130; downloaded and staged files of an update or an extension are removed. Once the new binary or an extension is being put in place, that step is finished first, and an update that has already replaced the binary ends successfully.

## ACP system instructions

ACP clients may send `systemPrompt` in `append` mode when creating, loading, resuming, or forking a session. `lh` accepts text blocks, places them before its own dynamic context in parent requests, and never turns them into user messages or passes them to child agents. They stay in memory for the running ACP host: a later lifecycle request that omits the field keeps them, one that supplies a prompt replaces them, and an empty list clears them. A new ACP host or client should send them again.

Mode, model and reasoning-effort changes over ACP apply to that session only and do not write configuration. `lh` does not accept MCP server definitions from the ACP client (protocol v1 initialization advertises `mcpCapabilities.stdio` as `false`); configure MCP servers in `/config` or with `lh ext mcp` instead.

## Development verification

CI runs formatting, strict clippy across all targets (slim on Linux, macOS and Windows, bundled on Linux), and the slim `lh-e2e` suite, including `code_rules`, on Linux, macOS, and Windows:

```sh
cargo fmt --all -- --check
cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/slim,lh-e2e/slim --all-targets -- -D warnings
cargo build --locked --profile ci -p lh-cli --no-default-features --features slim
cargo nextest run --locked --cargo-profile ci -p lh-e2e --no-default-features --features slim --no-fail-fast
```

On Linux, also verify the `bundled` feature variant with `cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/bundled,lh-e2e/bundled --all-targets -- -D warnings`. The suite resolves `lh` through `LH_BIN` first and otherwise probes the test executable's target-profile directory.
