# Extensions

An extension is a small [Lua](https://www.lua.org/) program that adds something to `lh`. Providers, web search, web pages and MCP are extensions too, so you can switch them off or replace them.

## Switching on and off

`/config`, Extensions lists them. `Enter` opens the settings and keys of one.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/extensions-light.webp">
  <img src="../images/extensions-dark.webp" alt="The extensions page of /config">
</picture>

If something is running, a change is saved at once and takes effect when it finishes.

## Installing

```sh
lh install git:github.com/acme/tavily-ext@v1.0.0
lh install ./my-extension
```

The source can be a git address or a folder. `@` chooses a tag, branch or commit. Installing again updates the extension.

| Command | What it does |
|---|---|
| `lh list` | Lists extensions and where they came from |
| `lh ext sync` | Updates all of them |
| `lh ext disable <name>` | Switches one off and keeps it |
| `lh remove <name>` | Removes one |

These commands work for all projects. With `-l` they work for this project only.

## Safety

An extension can reach files, commands and the network only if it says so in its `extension.toml`, and then each action still needs an [approval](../safety/approvals.md). `lh ext inspect <name>` shows its files.

Extensions that come with a project run only after you trust them, and `lh` asks again when they change. They cannot add a provider.
