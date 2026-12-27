# <img src="docs/images/icon.svg" width="36" height="36" alt=""> lh

[![CI](https://github.com/Junxiao-Liao/lh/actions/workflows/ci.yml/badge.svg)](https://github.com/Junxiao-Liao/lh/actions/workflows/ci.yml)

`lh` is a lightweight coding agent that runs in the terminal.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/goal-light.webp">
  <img src="docs/images/goal-dark.webp" alt="lh running a /goal in the terminal">
</picture>

Features:

- Lua extensions, which also provide the model providers and MCP.
- Lazy loading of skills and MCP tools.
- Optional microVM sandbox on Linux.

## Install

POSIX:

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

PowerShell 7+:

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

## Documentation

https://junxiao-liao.github.io/lh/
