# <img src="docs/images/icon.svg" width="36" height="36" alt=""> lh

[![CI](https://github.com/Junxiao-Liao/lh/actions/workflows/ci.yml/badge.svg)](https://github.com/Junxiao-Liao/lh/actions/workflows/ci.yml)

`lh` (lightweight harness) is a coding agent that runs in the terminal. It is a single Rust binary for Linux, macOS and Windows, and it uses the model provider you choose: Anthropic, OpenAI, Gemini, OpenRouter or any compatible API.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/goal-light.webp">
  <img src="docs/images/goal-dark.webp" alt="lh running a /goal in the terminal">
</picture>

Features:

- `/goal` keeps working turn after turn until the goal is reached or it needs you.
- Subagents run in the background. You can open, stop and resume them.
- Providers, web search, web fetch and MCP are Lua extensions. You can edit them and `/reload` without restarting.
- MCP tools are looked up when they are needed, so large servers don't fill the context.
- On Linux, shell commands can run in a microVM that has none of your credentials.
- `lh acp` serves the [Agent Client Protocol](https://agentclientprotocol.com/), so [acpc](https://github.com/Junxiao-Liao/acpc), Zed and other clients can use it.
- Settings, sessions and memory are kept in your user directories, not in the project.

## Install

Linux and macOS:

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

Windows, with PowerShell 7 or newer:

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

Then run `lh` in your project folder. On the first start it asks for a provider and a model.

## Documentation

- [Getting started](docs/getting-started.md)
- [Commands and /goal](docs/commands.md)
- [Extensions and MCP](docs/extensions.md)
- [Approvals and sandbox](docs/approvals-and-sandbox.md)
- [Using lh from an editor (ACP)](docs/acp.md)
- [Command line, settings and storage](docs/reference.md)

## Development

CI runs formatting, strict clippy across all targets (slim on Linux, macOS and Windows, bundled on Linux), and the slim `lh-e2e` suite, including `code_rules`, on Linux, macOS, and Windows:

```sh
cargo fmt --all -- --check
cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/slim,lh-e2e/slim --all-targets -- -D warnings
cargo build --locked --profile ci -p lh-cli --no-default-features --features slim
cargo nextest run --locked --cargo-profile ci -p lh-e2e --no-default-features --features slim --no-fail-fast
```

On Linux, also verify the `bundled` feature variant with `cargo clippy --locked --profile ci -p lh-core -p lh-cli -p lh-e2e --no-default-features --features lh-cli/bundled,lh-e2e/bundled --all-targets -- -D warnings`. The suite resolves `lh` through `LH_BIN` first and otherwise probes the test executable's target-profile directory.
