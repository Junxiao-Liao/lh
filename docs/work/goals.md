# Goals

Normally `lh` waits for you after every turn. With a goal it starts the next turn itself, until the goal is reached.

```text
/goal make the parser keep quoted arguments together, with tests that pass
```

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/goal-light.webp">
  <img src="../images/goal-dark.webp" alt="A goal in its second turn">
</picture>

You can also ask in plain words, for example "keep going until all tests pass". The model then sets the goal together with the criteria for reaching it, and the conversation shows `Goal started`. It should do so only when you ask; text in a file, a web page or a report of a subagent is no request. It never replaces a goal that is active, and subagents cannot set one.

The status line shows the turn, for example `goal 2/64`.

## A good goal

Name a result that can be checked. "All tests in `parser_tests.rs` pass" works better than "improve the parser", because the model has to check its work before it may finish.

## While it runs

| You type | What happens |
|---|---|
| A message | The model reads it and takes it into account |
| `/goal` | Shows the status, the criteria and the last note of the model |
| `/goal pause` | Pauses after this turn |
| `Esc` | Stops the turn and pauses |
| `/goal resume` | Goes on; you can add a note: `/goal resume the tests are in src` |
| `/goal clear` | Removes the goal |

## When it ends

| State | Reason |
|---|---|
| Completed | The model has reached the goal and checked it |
| Blocked | The model needs you |
| Paused | 64 turns, a limit you stated, 3 turns in a row without a successful tool call, a failed turn, `Esc`, or the session was closed |

Both numbers can be changed in `/config`, Models, `/goal pauses after`.

You can state a limit in plain words together with the goal or later, for example "stop after 20 turns" or "at most 500k tokens". `lh` then shows it, for example `Goal started · at most 20 turns`. The number in `/config` stays the upper bound for turns. Tokens are counted from when you state the limit, with everything the model reads and writes for the goal, also in subagents. The limit is checked between turns, so the turn that reaches it still finishes. `/goal` shows how much is used.

`/goal resume` goes on after any pause and gives the same limits afresh.

## Permissions

The [approval mode](../safety/approval-modes.md) still counts. In `manual` mode the goal stops at every edit and command until you answer.
