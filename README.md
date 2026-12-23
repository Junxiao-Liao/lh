# lh

`lh` is a lightweight harness — a fast [Rust](https://www.rust-lang.org/) terminal agent with OS-standard isolated storage, [Lua](https://www.lua.org/) extensions, an official lazy-loaded MCP client, durable subagents, an optional Linux microVM sandbox, and native [ACP](https://agentclientprotocol.com/) server mode.

## Core specialties

- **Zero-clutter OS-standard storage**: `lh` never writes to `<workspace>/.agents/`; global and per-project state live in isolated OS-standard user directories (`LH_DATA_DIR`, `LH_CONFIG_DIR`, `LH_CACHE_DIR`, `LH_STATE_DIR`) under `global/` and `projects/<slug>-<hash16>/`, with read-only compatibility discovery for existing `.agents/` assets
- **Everything-is-an-extension ([Lua](https://www.lua.org/) / [mlua](https://github.com/mlua-rs/mlua))**: model providers (Anthropic, OpenAI, Gemini, OpenRouter via `chat-completions`, or custom), MCP, web fetch, and web search are inspectable, overrideable Lua extensions that hot-reload with `/reload` and toggle per extension with schema-validated config/secrets
- **Official MCP, fetch & search extensions**: `mcp` (ON by default, idle when unconfigured) provides a host-bridged stdio and Streamable HTTP client gated by `ApprovalGate` with a lazy-loaded catalog (`mcp_search`, `mcp_call`) and ephemeral `4 MiB` / `2M`-instruction Lua code mode (`mcp_run`). `web_fetch` and `web_search` (DuckDuckGo) are ON by default; opt-in extensions (OFF by default until configured and enabled) cover search (`search_searxng`, `search_openserp`, `search_ddgs`), fetch/scrape (`fetch_trafilatura`, `fetch_scrapling`, `fetch_crawl4ai`, `fetch_firecrawl`), and all-in-one backends (`web_searxncrawl`, `web_searcharvester`)
- **Durable subagents & crash resilience**: native child subagents support `spawn`, `resume`, `cancel`, and `inspect` with hard entry-tree resume from each child database after reconciling dangling tool calls, decoupled background children from parent turn interrupts, and cross-process session ownership locks
- **Disk-bounded storage & retention GC**: tool/child/passage outputs use bounded spools, SQLite enforces WAL size limits with `TRUNCATE` checkpoints on clean close and `incremental_vacuum`, debug logs are buffered and rotated, staging lives in the cache directory, and throttled retention GC pairs with `lh storage status` / `lh storage prune`
- **Optional Linux microVM sandbox**: isolate shell commands inside a [microsandbox](https://github.com/microsandbox/microsandbox) microVM (`bundled` build) with harness state isolated outside the guest, no host credentials, and mediated egress
- **[ACP](https://agentclientprotocol.com/) server mode**: serve Agent Client Protocol (v1 and v2) over stdio via `lh acp` so editors and multi-harness clients can drive `lh`
- **Built in [Rust](https://www.rust-lang.org/)**: [Ratatui](https://ratatui.rs/) TUI + [Turso](https://turso.tech/) embedded SQLite ([Toasty](https://github.com/tokio-rs/toasty)) with branching history (`/tree`), Lua dynamic workflows (`/dynamic-workflow`), deep research (`/deep-research`), and unified non-TUI CLI progress bars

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

Both installer scripts and non-TUI CLI commands (`update`, `uninstall`, `sandbox setup`, `install`, `remove`, `ext sync`) render live progress/status bars on interactive terminals.

### Update or uninstall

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
| `/config` | Browse grouped settings pages (models, wire protocols, project/global scope, extensions enable/disable/config/secrets, storage retention); toggles apply immediately and multi-field edits apply automatically on exit without Save/Discard prompts |
| `/new` | Start a new session |
| `/resume [id]`, `/session [id]` | Open the session picker, or open a session by id; resumes replace the active session in place (single-session TUI, no tabs) |
| `/tree` (`Esc Esc`) | Inspect conversation branches and agent steps to rewind or edit without touching workspace files |
| `/fork`, `/clone` | Aliases: copy the full conversation tree (preserving the active leaf) into a new independent session without touching workspace files |
| `/plan` | Edit the session plan checklist |
| `/btw <question>` | Ask a side question without interrupting the turn |
| `/compact [instructions]` | Compact conversation context at the next boundary |
| `/context` | Show the next request's sections and free space |
| `/copy` | Copy the last assistant message |
| `/export` | Export the session transcript as a Markdown file under `<LH_DATA_DIR>/exports/` by default |
| `/subtask` | Delegate, resume, cancel, or inspect durable child subagents in a read-only in-window view (`Esc` returns) |
| `/dynamic-workflow` | Run a deterministic [Lua](https://www.lua.org/) dynamic workflow over child sessions |
| `/deep-research` | Run or resume a standalone deep research run with retained evidence |
| `/reload` | Reload extensions, providers, skills, and extension config keys live |
| `/skills` | Browse project, user, and built-in skills and prefill an invocation with Enter |
| `/<skill-name> [args]` | Invoke a skill directly from the composer or over ACP, appending arguments to the expanded prompt (`Tab` prefills) |
| `/help` | Show the read-only command and keybinding reference |

There is no `/setup` command: an unconfigured interactive launch opens onboarding automatically, and later changes belong in `/config`, `/login`, `/model`, and `/effort`.

In the composer, `@` searches hidden and gitignored workspace files as well as ordinary files, then inserts a literal `@path` citation without expanding file contents.

Configuration groups model slots, per-model protocol overrides, extensions, and storage retention limits, with project values overriding global values; `subagents.general.enabled` remains a raw configuration key rather than a setup toggle. The flat Deep Research page merges enabled search tools, tries enabled fetch tools in order as fallbacks, and distinguishes `none` (explicitly disabled) from unset or `*` (all installed). All `lh`-owned state lives under `<LH_DATA_DIR>/global/` and `<LH_DATA_DIR>/projects/<slug>-<hash16>/` (with cache and staging under `<LH_CACHE_DIR>`, exports under `<LH_DATA_DIR>/exports/`, and logs under `<LH_STATE_DIR>`); opening schema-v1 or v2 storage upgrades it forward-only to schema v3.

## CLI commands

| Command | Purpose |
|---|---|
| `lh [-e <path>]... [--no-alt-screen] [<prompt>]` | Start the interactive TUI (optional dev extensions, inline mode, or initial prompt) |
| `lh resume [--last \| <id>] [-e <path>]...` | Open the TUI session picker, or resume the latest / given session |
| `lh exec [options] [<prompt>]` | Run one prompt headlessly (`--model`, `-e`, `--json`, `--jsonl`, `--quiet`, `--session`, `--allow-mutations`; merges piped stdin) |
| `lh login [provider]` | Sign in to a configured provider interactively from the terminal |
| `lh acp [--login]` | Serve the [Agent Client Protocol](https://agentclientprotocol.com/) (v1 and v2) over stdio (or run terminal login with `--login`) |
| `lh sandbox setup [--image <ref>]` | Install the Linux microVM sandbox runtime and cache the guest image (`bundled`; invoked automatically by `install.sh` and `lh update`) |
| `lh storage [status [--all-projects] \| prune [--caches] [--all-projects] [--dry-run]]` | Inspect disk usage across project data, spools, logs, research runs, and caches, or prune expired sessions, spools, and caches |
| `lh update [--version <tag>] [--check]` | Update `lh` in place for the installed release variant, refresh unmodified official extensions, and ensure sandbox setup on `bundled` |
| `lh uninstall [-y\|--yes] [--remove-data]` | Remove the `lh` binary (asks whether to also remove user-space files) |
| `lh install <source\|official[:name]> [-l]` | Install an extension from git, a local directory, or built-in official extensions (`-l` for project scope) |
| `lh list` | List installed and overridden user/project extensions |
| `lh remove <name\|source> [-l]` | Remove an installed extension |
| `lh ext <list\|enable\|disable\|config\|mcp\|new\|copy\|sync\|diff\|revert\|verify\|inspect>` | Manage extension enablement, validated config, MCP servers (`add`/`remove`/`enable`/`disable`/`import`/`list`), starter scaffolds, overrides, sync (`--official`), diff, revert, verify, or inspect |
| `lh help [command]` | Show detailed `-h`/`--help` documentation for any command |

## ACP system instructions

ACP clients may send `systemPrompt` in `append` mode when creating, loading, resuming, or forking a session. `lh` accepts text blocks, prepends them to its own system context, keeps them for that running ACP host when later lifecycle requests omit the field, and replaces them when a request supplies a new prompt. Mode and reasoning-effort changes over ACP stay session-scoped in memory without racing global configuration writes. They are runtime client instructions rather than project files or session database content, so a new ACP host or client should send them again. `lh` does not accept ACP-injected MCP server definitions (protocol v1 initialization advertises `mcpCapabilities.stdio` as `false`); configure MCP servers via `lh ext mcp` or `/config` instead.

## Development verification

CI runs formatting, strict clippy across all targets (Linux slim, Linux bundled, macOS slim, Windows slim), and feature-mirrored `lh-e2e` suites (including `code_rules`) on Linux, macOS, and Windows:

```sh
cargo fmt --all -- --check
cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/slim,lh-e2e/slim --all-targets -- -D warnings
cargo build --locked --profile ci -p lh-cli --no-default-features --features slim
cargo nextest run --locked --cargo-profile ci -p lh-e2e --no-default-features --features slim --no-fail-fast
```

On Linux, also verify the `bundled` feature variant with `cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/bundled,lh-e2e/bundled --all-targets -- -D warnings`. The suite resolves `lh` through `LH_BIN` first and otherwise probes the test executable's target-profile directory.
