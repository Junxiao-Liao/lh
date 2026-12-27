# Using lh from an editor (ACP)

`lh acp` speaks the [Agent Client Protocol](https://agentclientprotocol.com/) (versions 1 and 2) over stdio, so any ACP client can start it. Connect a provider in `lh` first, or run `lh acp --login`.

## acpc

[acpc](https://github.com/Junxiao-Liao/acpc) detects an installed `lh` and lists it in `/connect`.

## Zed

```json
{
  "agent_servers": {
    "lh": { "type": "custom", "command": "lh", "args": ["acp"] }
  }
}
```

## What works over ACP

- Streaming text, reasoning, plans, tool calls and approvals, and replay when a session is loaded.
- Most slash commands. A `/goal` runs all its turns inside the prompt that started it; `/goal pause`, `status` and `clear` can be sent while it runs.
- Images from tool results, at most four images and 8 MiB per result.
- Context usage after every step.
- Sending a message while a turn is running.

## System instructions and session settings

ACP clients may send `systemPrompt` in `append` mode when creating, loading, resuming, or forking a session. `lh` accepts text blocks, places them before its own dynamic context in parent requests, and never turns them into user messages or passes them to child agents. They stay in memory for the running ACP host: a later lifecycle request that omits the field keeps them, one that supplies a prompt replaces them, and an empty list clears them. A new ACP host or client should send them again.

Mode, model and reasoning-effort changes over ACP apply to that session only and do not write configuration. `lh` does not accept MCP server definitions from the ACP client (protocol v1 initialization advertises `mcpCapabilities.stdio` as `false`); configure MCP servers in `/config` or with `lh ext mcp` instead.
