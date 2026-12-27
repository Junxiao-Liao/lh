# Writing an extension

The quickest way is to ask `lh`. It has a built-in skill for this:

```text
/extension-authoring add a tool that looks up a ticket in our tracker
```

## By hand

```sh
lh ext new ticket
```

This creates a folder with two files. `extension.toml` says what the extension is and what it may do:

```toml
name = "ticket"
version = "0.1.0"
description = "Looks up tickets"
entry = "main.lua"
primitives = ["fetch"]
kinds = ["tool"]
```

`main.lua` contains the program:

```lua
register_tool("ticket", "Look up a ticket by its number", {
  type = "object",
  properties = { number = { type = "integer" } },
  required = { "number" },
}, function(args)
  local answer = fetch("https://tracker.example.com/api/" .. args.number)
  return answer.body
end)
```

Then check it, and load it with `/reload`:

```sh
lh ext verify ticket
```

To try a folder without installing it, start `lh -e ./ticket`.

## What it can add

| Kind | Function |
|---|---|
| A tool for the model | `register_tool` |
| A slash command | `register_command` |
| A hook that runs before or after a turn or a tool call | `register_hook` |
| A provider | The `[provider]` section of `extension.toml` |

## What it can use

`primitives` lists the ones it needs: `fetch`, `exec`, `read-file`, `write-file`, `log`, `time`. Others do not exist for the script.

## Changing an existing one

```sh
lh ext copy web_search
```

`lh` now uses your copy, and the original can still be updated. `lh ext diff web_search` shows your changes, and `lh ext revert web_search` goes back to the original.
