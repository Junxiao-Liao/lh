# lh

[Rust](https://www.rust-lang.org/) [Ratatui](https://ratatui.rs/) harness, (aiming at) low memory usage, optional [microsandbox](https://github.com/microsandbox/microsandbox) microVM, [Turso](https://turso.tech/) embedded DB storage ([Toasty](https://github.com/tokio-rs/toasty)), and a [Lua](https://www.lua.org/) ([mlua](https://github.com/mlua-rs/mlua)) extension system.

## Core specialties

- **Single binary:** `lh-core` engine crate and `lh-cli` frontend (TUI, headless `lh exec`, stdio `lh acp`) with no idle session workers.
- **Prefer project level storage:** settings, sessions, plans, and memories live under `.agents/` per project; user defaults, credentials, and user extensions live in `~/.local/share/lh/`.
- **Optional Linux microVM sandbox (`bundled` vs `slim`):** `bundled` isolates shell/file execution and mediated egress in a KVM [microsandbox](https://github.com/microsandbox/microsandbox) VM; `slim` runs directly on the host (Linux, macOS, Windows).
- **[ACP](https://agentclientprotocol.com/) compatible:** serves Agent Client Protocol v1 and v2 over stdio (`lh acp`) and can delegate to external ACP agents.
- **Permission modes (`Shift+Tab`):** `manual`, `allow_edits`, `auto`, and `yolo`.
- **[Lua](https://www.lua.org/) extension system:** add custom providers, tools, and deterministic workflows in Lua (`lh install`, `lh ext`, `/reload`), with no MCP layer.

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
| `/login`, `/connect` | Manage provider API keys or subscription sign-in |
| `/logout` | Remove a stored credential |
| `/model` | Search and select the session model |
| `/effort`, `/thinking` | Set reasoning effort / thinking level |
| `/config` | Read and edit configuration and grants |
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
| `/workflow` | Run a deterministic [Lua](https://www.lua.org/) workflow over child sessions |
| `/research` | Run or resume a standalone deep research run with retained evidence |
| `/reload` | Reload extensions, providers, and extension config keys live |
| `/help` | Show commands and keybindings |

## CLI commands

| Command | Purpose |
|---|---|
| `lh [-e <path>]...` | Start the interactive TUI (optionally load dev extensions for this run) |
| `lh resume [--last \| <id>] [-e <path>]...` | Open the TUI session picker, or resume the latest / given session |
| `lh exec [options] [<prompt>]` | Run one prompt headlessly (`--json`, `--jsonl`, `--session`, `--allow-mutations`) |
| `lh acp` | Serve the [Agent Client Protocol](https://agentclientprotocol.com/) (v1 and v2) over stdio |
| `lh update [--version <tag>] [--check]` | Update `lh` in place for the installed release variant |
| `lh uninstall` | Remove the `lh` binary while preserving user state and sessions |
| `lh install <source> [-l]` | Install an extension from git or a local directory (`-l` for project scope) |
| `lh list` | List installed and overridden user/project extensions |
| `lh remove <name\|source> [-l]` | Remove an installed extension |
| `lh ext <copy\|sync\|diff\|revert>` | Override, sync, diff, or revert extensions |
| `lh help [command]` | Show detailed `-h`/`--help` documentation for any command |
