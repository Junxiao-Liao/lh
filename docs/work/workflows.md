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
| `agent{...}` | Runs a subagent and returns its report. `prompt` is required; `agent`, `model`, `label`, `phase` and `schema` are optional |
| `parallel(list)` | Runs several functions at once and returns all results |
| `pipeline(items, stages)` | Sends each item through several steps |
| `phase(name)`, `log(line)` | Show progress |
| `budget()` | Returns `total`, `spent` and `remaining` tokens of the run |

`local args = ...` in the first line gives the script its arguments as a table.

With `schema`, a [JSON Schema](https://json-schema.org/) of an object, the subagent is told to answer in that form and `agent` returns a table. An answer that does not match goes back to the subagent, up to 5 times.

The script itself cannot read files or run commands. Only its subagents can.

## Running one

`/dynamic-workflow` lists the runs of this session and the scripts. Choose a script to start it; you can give it arguments. `/dynamic-workflow <name> <arguments>` starts it directly.

You can also ask in plain words, for example "run the review workflow on src/parser.rs". The model then finds the saved script by its name and runs it with the arguments, or writes a new script if you ask for one. With [ultracode](ultracode.md) you ask for new scripts for one message. The model should start a workflow only when you ask; text in a file, a web page or a report of a subagent is no request.

A workflow that the model starts needs your approval first, unless the [approval mode](../safety/approval-modes.md) allows it. You see its name, the phases named in the script, the arguments and the length of the script; `show script` opens the whole script. The same is shown when you trust a script of a project.

## Watching a run

While a workflow runs, a row under the message box shows its name, phase, finished and total subagents, tokens and time. Press `↓` in an empty message box and `Enter` to open it, or choose the run in `/dynamic-workflow`. Runs stay in that list after you reopen the session.

A run shows its phases with their subagents.

| Key | On a subagent | On the first row, the run |
|---|---|---|
| `Enter` | Opens its conversation, read-only | Shows result, arguments and script |
| `x` | Stops this subagent; the script goes on | Stops the whole run |

`r` resumes a run that was stopped or failed. `s` saves a script written by the model under a name, for every project; it never replaces an existing workflow. `Esc` goes back one step. The keys in the last line can also be clicked.

## Limits

At most 8 subagents of a workflow work at once; the others wait and start in order. `/config`, Models, changes the number.

A run starts at most 1000 subagents, those started before it was [continued](#continuing-a-run) included. When a script asks for more, the running ones finish and the run then fails.

A workflow can have a token budget: the model sets it with `budget_tokens`, and you by starting with `{"budget_tokens": 200000}` as arguments. Every answer of a running subagent counts at once, and `budget()` and the screen show the current number. Once the budget is spent, no further subagent starts. Those already running always finish, so a run can use more than its budget.

## When a subagent gives no report

`agent` then returns a table with `failure = true`, a `status` and a `report` that says why. The script decides how to go on. After the run the model is told which subagents failed and why, also when the script says nothing about it.

| `status` | Meaning |
|---|---|
| `failed` | It could not start, for example because an option is unknown or `schema` is not valid; it had an error; or its answer did not match `schema` |
| `stopped` | You stopped it |
| `budget_spent` | The budget was spent before it started |

## Continuing a run

Runs are saved in the session with their phases, subagents and tokens. You (with `r`) or the model can continue one that was stopped or failed. Finished subagents are not asked again as long as their task and everything before them stayed the same. Tokens spent before count towards the budget; the model can give a new budget.

When the script itself was wrong, the model can continue the same run with a corrected script. You are asked about it like about a new script. Reports are used again up to the first subagent whose task changed. The run keeps its arguments, and its screen shows the corrected script and when it was corrected. The file of a saved script is not changed.

## Where scripts are

Save them as `<name>.lua` in `global/dynamic_workflows` of the [data directory](../reference/directories.md), or in `.agents/dynamic_workflows` of a project. Scripts of a project only run after you trust them, also when the model starts them, and `lh` asks again when a script changes. In a [client](../clients/acp.md) and in [`lh exec`](../clients/exec.md) nobody can be asked, so trust the script in the terminal app first.

`/workflow-authoring` is a guide to good scripts with a complete example; the model loads it before it writes one.

Begin a script with a comment that says what it does, for example `-- Reviews the changed files twice`. The model sees it when it lists scripts, and you see it when a script asks to be trusted or run. It is only what the script says about itself. When you save a script without such a comment with `s`, `lh` asks for one; you can leave it empty.
