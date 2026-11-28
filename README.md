# lh

[Rust](https://www.rust-lang.org/) [Ratatui](https://ratatui.rs/) harness, (aiming at) low memory usage, optional [microsandbox](https://github.com/microsandbox/microsandbox) microVM, [Turso](https://turso.tech/) embedded DB storage ([Toasty](https://github.com/tokio-rs/toasty)), and a [Lua](https://www.lua.org/) ([mlua](https://github.com/mlua-rs/mlua)) extension system.

## Core specialties

- **Single binary:** `lh-core` engine crate and `lh-cli` frontend (TUI, headless `lh exec`, stdio `lh acp`) with no idle session workers.
- **Prefer project level storage:** settings, sessions, plans, and memories live under `.agents/` per project; user defaults, credentials, and user extensions live in `~/.local/share/lh/`.
- **Optional Linux microVM sandbox (`bundled` vs `slim`):** `bundled` isolates shell/file execution and mediated egress in a KVM [microsandbox](https://github.com/microsandbox/microsandbox) VM; `slim` runs directly on the host (Linux, macOS, Windows).
- **[ACP](https://agentclientprotocol.com/) compatible:** serves Agent Client Protocol v1 and v2 over stdio (`lh acp`) and can delegate to external ACP agents.
- **Permission modes (`Shift+Tab`):** `manual`, `allow_edits`, `auto`, `more_auto`, and `yolo`.
- **[Lua](https://www.lua.org/) extension system:** official provider (`openrouter`, `openai`, `anthropic`, `gemini`) and web (`web_fetch`, `web_search`) extensions ship under `extensions/`, auto-install on first launch (or via `lh install official`), and support live overrides and custom workflows (`lh install`, `lh ext`, `/reload`), with no MCP layer.
- **Terminal-native TUI:** inherits your terminal palette by default (`theme = "auto"`), renders rich Markdown and inline diffs, supports full-frame drag-select auto-copy (exact Markdown in transcript, cell text everywhere else; `Ctrl+S` toggles native Copy Mode), click-to-cursor across all inputs, explicit model-context visibility tags, unified `Ctrl+O` full/brief output toggle, inline `/` and `@` fuzzy completion, and `--no-alt-screen` inline fallback.

## Install

Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

Windows:

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

Update or uninstall:

```sh
lh update
lh uninstall
```

## Slash commands (`/`)

| Command | Description |
|---|---|
| `/login`, `/connect` | Connect providers, add custom API providers interactively, or manage keys |
| `/logout` | Remove a stored credential |
| `/model` | Search and select the session model |
| `/effort`, `/thinking` | Adjust reasoning effort on a 0–1 slider bar |
| `/config` | Browse named settings pages, extensions, subagents, research tools and grants |
| `/new` | Start a new session |
| `/resume [id]`, `/session [id]` | Open the session picker, or open a session by id |
| `/tree` (`Esc Esc`) | Rewind the conversation to an earlier entry |
| `/plan` | Edit the session plan checklist |
| `/btw <question>` | Ask a side question without interrupting the turn |
| `/compact [instructions]` | Compact conversation context at the next boundary |
| `/context` | Show the next request's sections and free space |
| `/copy` | Copy the last assistant message |
| `/learn-auto` | Study the project for auto mode |
| `/subtask` | Delegate a task to a subagent |
| `/dynamic-workflow` | Run a deterministic [Lua](https://www.lua.org/) dynamic workflow over child sessions |
| `/research` | Run or resume a standalone deep research run with retained evidence |
| `/reload` | Reload extensions, providers, and extension config keys live |
| `/help` | Show commands and keybindings |

## CLI commands

| Command | Purpose |
|---|---|
| `lh [-e <path>]... [--no-alt-screen] [<prompt>]` | Start the interactive TUI (optional dev extensions, inline mode, or initial prompt) |
| `lh resume [--last \| <id>] [-e <path>]...` | Open the TUI session picker, or resume the latest / given session |
| `lh exec [options] [<prompt>]` | Run one prompt headlessly (`--model`, `-e`, `--json`, `--jsonl`, `--quiet`, `--session`, `--allow-mutations`; merges piped stdin) |
| `lh acp` | Serve the [Agent Client Protocol](https://agentclientprotocol.com/) (v1 and v2) over stdio |
| `lh update [--version <tag>] [--check]` | Update `lh` in place for the installed release variant |
| `lh uninstall [-y\|--yes] [--remove-data]` | Remove the `lh` binary (asks whether to also remove user-space files) |
| `lh install <source\|official[:name]> [-l]` | Install an extension from git, a local directory, or built-in official extensions (`-l` for project scope) |
| `lh list` | List installed and overridden user/project extensions |
| `lh remove <name\|source> [-l]` | Remove an installed extension |
| `lh ext <copy\|sync\|diff\|revert>` | Override, sync, diff, or revert extensions |
| `lh help [command]` | Show detailed `-h`/`--help` documentation for any command |
