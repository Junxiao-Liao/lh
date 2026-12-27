# MCP servers

An [MCP](https://modelcontextprotocol.io/) server is a program that offers tools to a model, for example for a database or an issue tracker.

## Adding one

A server that runs on your computer:

```sh
lh ext mcp add files -- npx -y @modelcontextprotocol/server-filesystem .
```

A server with an address:

```sh
lh ext mcp add tracker --url https://mcp.example.com --header 'Authorization=Bearer ${TRACKER_TOKEN}'
```

| Option | What it does |
|---|---|
| `--env NAME=value` | Sets an environment variable |
| `--cwd <folder>` | Starts the command there |
| `--description <text>` | Tells the model what the server is for |
| `--idle-timeout <seconds>` | Stops the server when it is not used for so long |
| `--project` | Adds it for this project only |

You can do the same in `/config`, Extensions, `mcp`. `lh ext mcp import <file>` reads an `mcp.json` of another program.

## Managing them

`lh ext mcp list`, `enable <name>`, `disable <name>`, `remove <name>`.

## Tokens

A token should not stand in the settings as plain text. Save it with `lh ext mcp secret tracker token`, and write <code>&#123;&#123;secret:token&#125;&#125;</code> in the header where it belongs.

## How the model uses them

Many tools would fill the [context window](../models/context-window.md). So the model only sees a short list of servers and looks up the rest when needed.

| Tool | What it does |
|---|---|
| `mcp_search` | Finds tools and shows how to call them |
| `mcp_call` | Calls one |
| `mcp_run` | Runs a short script that calls several |

Every call follows the [approval mode](../safety/approval-modes.md).

## When a server runs

It starts with its first use and stops with the session. If it stops earlier, the next call starts it again. `lh` asks before it starts a server that was added for a project, and again when its command changes.
