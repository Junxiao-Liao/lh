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
| `budget()` | Returns `total`, `spent` and `remaining` tokens of the run |

The script itself cannot read files or run commands. Only its subagents can.

## Running one

`/dynamic-workflow` lists the scripts and asks for arguments. The model can also write and run one itself; then you see the script and approve it.

## Limits

At most 8 subagents of a workflow work at once; the others wait and start in order. `/config`, Models, changes the number.

A workflow can have a token budget: the model sets it with `budget_tokens`, and you by starting with `{"budget_tokens": 200000}` as arguments. Once it is spent, no further subagent starts. Those already running finish, so a run can use somewhat more than its budget.

## When a subagent gives no report

`agent` then returns a table with `failure = true`, a `status` and a `report` that says why. The script decides how to go on.

| `status` | Meaning |
|---|---|
| `failed` | It could not start, had an error, or its answer did not match `schema` |
| `stopped` | You stopped it |
| `budget_spent` | The budget was spent before it started |

## Continuing a run

Runs are saved in the session with their phases, subagents and tokens. The model can continue one that was interrupted or failed. Finished subagents are not asked again as long as their task and everything before them stayed the same. Tokens spent before count towards the budget; a new budget can be given.

## Where scripts are

Save them as `<name>.lua` in `global/dynamic_workflows` of the [data directory](../reference/directories.md), or in `.agents/dynamic_workflows` of a project. Scripts of a project only run after you trust them.
