# Command line

`lh <command> --help` shows every option.

| Command | What it does |
|---|---|
| `lh ["<prompt>"]` | Starts the terminal app, with a first message if you give one |
| `lh resume` | [Continues a session](../sessions/resume.md) |
| `lh exec` | [Runs one prompt](../clients/exec.md) without the terminal app |
| `lh login` | Connects a [provider](../models/providers.md) |
| `lh acp` | Serves [editors and other clients](../clients/acp.md) |
| `lh install`, `lh list`, `lh remove` | Manage [extensions](../extensions/extensions.md) |
| `lh ext` | Everything else about [extensions](../extensions/write.md) and [MCP servers](../extensions/mcp.md) |
| `lh sandbox setup` | Downloads the [sandbox](../safety/sandbox.md) |
| `lh storage` | Shows and frees [disk space](cleanup.md) |
| `lh update`, `lh uninstall` | [Update and remove](../start/update.md) |

## Options of lh and lh resume

| Option | What it does |
|---|---|
| `-e <folder>` | Loads an extension for this run |
| `--no-alt-screen` | Draws below the shell prompt instead of on a screen of its own |
| `--version` | Shows version and variant |

`Ctrl+C` during an update or an installation cancels it safely and exits with code 130.
