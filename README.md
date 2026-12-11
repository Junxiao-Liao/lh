# lh

[Rust](https://www.rust-lang.org/) [Ratatui](https://ratatui.rs/) harness, (aiming at) low memory usage, optional [microsandbox](https://github.com/microsandbox/microsandbox) microVM, [Turso](https://turso.tech/) embedded DB storage ([Toasty](https://github.com/tokio-rs/toasty)), and a [Lua](https://www.lua.org/) ([mlua](https://github.com/mlua-rs/mlua)) extension system.

## Core specialties

- **Prefer project level storage**
- **Optional Linux microVM sandbox**
- **[ACP](https://agentclientprotocol.com/)**
- **[Lua](https://www.lua.org/) extension system**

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
| `/config` | Browse nine grouped settings pages with conditional model slots, global/per-model wire protocol overrides, project/global scope and extension controls |
| `/setup` | Review the setup checklist and focused pages for Provider, Model & Effort, Permissions, Editing, Subagents, and Extensions |
| `/new` | Start a new session |
| `/resume [id]`, `/session [id]` | Open the session picker, or open a session by id |
| `/tree` (`Esc Esc`) | Inspect conversation branches and agent steps to rewind or edit |
| `/plan` | Edit the session plan checklist |
| `/btw <question>` | Ask a side question without interrupting the turn |
| `/compact [instructions]` | Compact conversation context at the next boundary |
| `/context` | Show the next request's sections and free space |
| `/copy` | Copy the last assistant message |
| `/export` | Export the session transcript as a Markdown file in the workspace |
| `/learn-auto` | Study the project for auto mode |
| `/subtask` | Delegate a task to a subagent |
| `/dynamic-workflow` | Run a deterministic [Lua](https://www.lua.org/) dynamic workflow over child sessions |
| `/research` | Run or resume a standalone deep research run with retained evidence |
| `/reload` | Reload extensions, providers, skills, and extension config keys live |
| `/skills` | Browse project, user and built-in skills and prefill an invocation with Enter |
| `/<skill-name> [args]` | Invoke a skill directly from the composer or over ACP, appending arguments to the expanded prompt; use Tab in slash completion to prefill the command |
| `/help` | Show commands and keybindings |

`lh` replays provider-native thinking when the original provider endpoint and model are still selected; `/effort` changes how much reasoning the model is asked to do, not which earlier reasoning is replayed. Older sessions retain existing replay behavior for Messages, Responses, and Gemini. Older Chat Completions records do not identify the original reasoning field and are not replayed.

In the composer, `@` searches hidden and gitignored workspace files as well as ordinary files, while skipping VCS internals and lh internal state.

## CLI commands

| Command | Purpose |
|---|---|
| `lh [-e <path>]... [--no-alt-screen] [<prompt>]` | Start the interactive TUI (optional dev extensions, inline mode, or initial prompt) |
| `lh resume [--last \| <id>] [-e <path>]...` | Open the TUI session picker, or resume the latest / given session |
| `lh exec [options] [<prompt>]` | Run one prompt headlessly (`--model`, `-e`, `--json`, `--jsonl`, `--quiet`, `--session`, `--allow-mutations`; merges piped stdin) |
| `lh login [provider]` | Sign in to a configured provider interactively from the terminal |
| `lh acp [--login]` | Serve the [Agent Client Protocol](https://agentclientprotocol.com/) (v1 and v2) over stdio (or run terminal login with `--login`) |
| `lh sandbox setup [--image <ref>]` | Install the Linux microVM sandbox runtime and cache the guest image (`bundled`; invoked automatically by `install.sh` and `lh update`) |
| `lh update [--version <tag>] [--check]` | Update `lh` in place for the installed release variant, refresh unmodified official extensions, and ensure sandbox setup on `bundled` |
| `lh uninstall [-y\|--yes] [--remove-data]` | Remove the `lh` binary (asks whether to also remove user-space files) |
| `lh install <source\|official[:name]> [-l]` | Install an extension from git, a local directory, or built-in official extensions (`-l` for project scope) |
| `lh list` | List installed and overridden user/project extensions |
| `lh remove <name\|source> [-l]` | Remove an installed extension |
| `lh ext <new\|copy\|sync\|diff\|revert>` | Create starter extensions, override, sync (`--official` for built-in pack), diff, or revert extensions |
| `lh help [command]` | Show detailed `-h`/`--help` documentation for any command |

The model can ask one to four questions at once in the TUI or through ACP clients with form elicitation. Headless `lh exec` does not expose the question tool or wait for approval; it reports a denied action that requires approval with exit code 3.
