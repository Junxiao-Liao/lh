# Editors and other clients

The [Agent Client Protocol](https://agentclientprotocol.com/) (ACP) connects editors and other programs to coding agents. `lh acp` speaks versions 1 and 2 of it. The client starts this command itself.

Connect a [provider](../models/providers.md) first, in `lh` or with `lh acp --login`.

## acpc

[acpc](https://github.com/Junxiao-Liao/acpc) finds an installed `lh` and lists it in `/connect`.

## Zed

Add this to the settings of Zed:

```json
{
  "agent_servers": {
    "lh": { "type": "custom", "command": "lh", "args": ["acp"] }
  }
}
```

## What is different

| | In a client |
|---|---|
| Commands | Most slash commands work |
| Goals | All turns of a `/goal` run inside the message that started it. `/goal pause`, `/goal status` and `/goal clear` work meanwhile |
| Long commands | Stopped after 5 minutes, see [Background commands](../work/background-commands.md#moving-one-there) |
| Pictures | Pictures from tools are sent to the client, at most four and 8 MiB per result |
| Mode, model, effort | A change counts for this session and is not saved |
| MCP servers | Those of the client are not used; add them [in `lh`](../extensions/mcp.md) |

## System prompt

This is for people who write a client. `lh` accepts `systemPrompt` in `append` mode when a session is created, loaded, resumed or forked. The text comes before the context of `lh` and is not passed to subagents. Leaving the field out keeps the text, another text replaces it, and an empty list removes it. It is not saved: a new `lh acp` process needs it again.
