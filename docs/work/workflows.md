# Workflows

A workflow is a [Lua](https://www.lua.org/) script that decides which subagents run and in which order. Use one for work that should go the same way every time.

## Example

```lua
local reviews = parallel({
  function() return agent({ agent = "explore", prompt = "Find bugs in src/parser.rs" }) end,
  function() return agent({ agent = "explore", prompt = "Find missing tests for src/parser.rs" }) end,
})
return agent({ agent = "explore", prompt = "Combine these reviews:\n" .. table.concat(reviews, "\n") })
```

| Function | What it does |
|---|---|
| `agent{...}` | Runs a subagent and returns its report. `prompt` is required; `agent`, `model`, `label` and `schema` are optional |
| `parallel(list)` | Runs several functions at once and returns all results |
| `pipeline(items, stages)` | Sends each item through several steps |
| `phase(name)`, `log(line)` | Show progress |
| `budget()` | Returns the token budget of the run |

The script itself cannot read files or run commands. Only its subagents can.

## Running one

`/dynamic-workflow` lists the scripts and asks for arguments. The model can also write and run one itself; then you see the script and approve it.

## Where scripts are

Save them as `<name>.lua` in `global/dynamic_workflows` of the [data directory](../reference/directories.md), or in `.agents/dynamic_workflows` of a project. Scripts of a project only run after you trust them.
