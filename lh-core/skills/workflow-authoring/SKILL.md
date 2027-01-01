---
name: workflow-authoring
description: Write dynamic_workflow scripts that divide work well, check results and report what is missing.
---

# Writing a workflow script

The description of the `dynamic_workflow` tool lists the functions. This guide is about using them well.

## Before the script

- Find the list of work yourself first (files, modules, questions) with ordinary tools, and pass it in `arguments`. A script cannot look anything up, and an agent asked to "find everything" finds something different each time.
- Child agents only have workspace tools (`read`, `bash`, and `edit`/`write` for `general`), never web search/fetch or MCP — gather any web or MCP data yourself first and pass it in `arguments`.
- Match the number of agents to the task: a handful for a question, one per real unit for a survey. An agent that only reads one small file costs more than it brings. Set `budget_tokens` when the list is long.
- Begin with a comment line that says what the script does. The user sees it when approving.

## Writing prompts

- An agent knows nothing but its prompt. Name the goal, the exact files, what counts as a result, and what to leave alone.
- Build prompts in Lua with string concatenation (`..`), not template placeholders like `${var}` (Lua strings have no interpolation).
- Use `schema` when the script reads the answer, and plain text when only a person or another agent does.
- Give every agent a `label` that tells it apart from the others.

## Order of work

- Use `pipeline` when each item can go on alone. Use `parallel` followed by a common step only if that step needs all results at once, for example to remove duplicates.
- Remove duplicates in Lua against everything seen so far, also against what was rejected before; otherwise a loop finds the same things again.
- A loop needs an end: a round without anything new, a number of rounds, or `budget().remaining`.

## Checking

- Let other agents check findings, never the one that reported them. Ask them to refute, because an agent asked to confirm usually agrees. Give each several findings at once instead of starting one agent per finding.
- Every `agent` call can return a failure table. Look at `failure` before using the result, and keep the item as not done.
- Return what was left out: failed items, unchecked findings, limits that cut the list. A short result must not look like a complete one.

## Edits

- `general` agents share one workspace. Give agents that work at the same time separate files, and let one agent at the end build and test the whole.

## Example

Run it with `arguments` such as `{"files": ["src/a.rs", "src/b.rs"]}`.

```lua
-- Looks for bugs in the given files and keeps those that a second agent cannot refute
local args = ...
local BATCH = 5

local found_schema = {
  type = "object",
  required = { "bugs" },
  properties = {
    bugs = {
      type = "array",
      items = {
        type = "object",
        required = { "place", "claim" },
        properties = { place = { type = "string" }, claim = { type = "string" } },
      },
    },
  },
}
local refuted_schema = {
  type = "object",
  required = { "refuted" },
  properties = { refuted = { type = "array", items = { type = "integer" } } },
}

local left_out = {}

phase("find")
local reviews = pipeline(args.files, {
  function(file)
    return agent({
      label = "review " .. file,
      prompt = "Read " .. file .. " and what it calls. Report bugs that make it do something wrong, "
        .. "no style remarks. place is path:line, claim says what goes wrong and when.",
      schema = found_schema,
    })
  end,
})

local bugs, seen = {}, {}
for index, review in ipairs(reviews) do
  if review.failure then
    table.insert(left_out, "not reviewed: " .. args.files[index])
  else
    for _, bug in ipairs(review.bugs) do
      if not seen[bug.place] then
        seen[bug.place] = true
        table.insert(bugs, bug)
      end
    end
  end
end

phase("refute")
local checks = {}
for first = 1, #bugs, BATCH do
  table.insert(checks, function()
    local last = math.min(first + BATCH - 1, #bugs)
    local lines = {}
    for number = first, last do
      table.insert(lines, number .. ". " .. bugs[number].place .. ": " .. bugs[number].claim)
    end
    local verdict = agent({
      label = "refute " .. first .. "-" .. last,
      prompt = "Try to refute each claim by reading the code. refuted lists the numbers of claims "
        .. "that are wrong or cannot happen.\n" .. table.concat(lines, "\n"),
      schema = refuted_schema,
    })
    return { first = first, last = last, verdict = verdict }
  end)
end

local confirmed = {}
for _, check in ipairs(parallel(checks)) do
  local refuted = {}
  for _, number in ipairs(check.verdict.refuted or {}) do
    refuted[number] = true
  end
  for number = check.first, check.last do
    if check.verdict.failure then
      table.insert(left_out, "not checked: " .. bugs[number].place .. ": " .. bugs[number].claim)
    elseif not refuted[number] then
      table.insert(confirmed, bugs[number])
    end
  end
end

return { confirmed = confirmed, left_out = left_out }
```

## After a failure

The tool result lists agents that failed. If the script itself was wrong, call the tool with `resume` and the corrected `script`: reports are reused up to the first call that changed, so keep earlier calls and prompts as they were.
