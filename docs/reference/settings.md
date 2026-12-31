# Settings

`/config` contains all settings.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/config-light.webp">
  <img src="../images/config-dark.webp" alt="The models page of /config">
</picture>

| Page | What is there |
|---|---|
| Models | [Models](../models/model.md) and effort for each kind of work, the [context window](../models/context-window.md) if unknown, limits of [goals](../work/goals.md), [workflows](../work/workflows.md#limits) and [commands](../work/background-commands.md) in clients and scripts, the word [ultracode](../work/ultracode.md), API format |
| Approvals | [Approval mode](../safety/approval-modes.md) and saved permissions |
| Editing | [Editing mode](editing-mode.md) |
| Extensions | [Extensions](../extensions/extensions.md), their settings and keys, and [MCP servers](../extensions/mcp.md) |
| Appearance | [Theme](themes.md) |
| Storage | Limits for the [cleanup](cleanup.md) and the size of the debug log |

A change is saved at once. There is no save button.

## Project and global

`Ctrl+S` switches between settings for this project and settings for all projects. If both have a value, the one of the project counts.

## Settings that cannot be read

After an update or a manual change a value may no longer be valid. `lh` names it at the start and uses the default. For the approval mode and for lists of allowed hosts it uses the strictest value, so that a mistake never allows more.
