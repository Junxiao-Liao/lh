# Commands and /goal

## Work toward a goal

With `/goal`, `lh` keeps going without waiting for you after each turn:

```text
/goal make the parser keep quoted arguments together, with tests that pass
```

It stops when the model reports that the goal is reached and checked, or that it is blocked. The status line shows the turn count, for example `goal 2/64`.

| You type | What happens |
|---|---|
| A message | It is read before the next goal turn, so you can correct the work |
| `Esc` | The turn stops and the goal pauses |
| `/goal` | Shows the status, the success criteria and the model's last note |
| `/goal pause` | Pauses after the current turn |
| `/goal resume [note]` | Continues, optionally with a note to the model |
| `/goal clear` | Removes the goal |

A goal also pauses after 64 turns, after 3 turns in a row without a successful tool call, when a turn fails, and when you close the session. The two limits can be changed in `/config` under Models. Approvals still apply: in `manual` mode the goal waits for your answer.

Goals work best when the result can be checked, for example "the tests in `parser_tests.rs` pass" rather than "improve the parser".

## All commands

| Command | Description |
|---|---|
| `/login [text]`, `/connect` | Connect providers, add custom API providers interactively, or manage keys; the text is what to search for |
| `/logout [text]` | Remove a saved API key or sign-in |
| `/model [text]` | Choose the model and its effort for this project or globally (`Ctrl+S`); the text is a provider or what to search for |
| `/effort`, `/thinking` | Choose the effort: how much the model reasons before it answers |
| `/config` | Settings by page: models and API format, approvals, editing, extensions, theme, storage limits. `Ctrl+S` chooses whether changes apply to this project or to all of them; the settings of an extension are saved when you leave them |
| `/new` | Start a new session. While something runs, `/new`, `/resume` and `/fork` need a second `Enter`, which stops it |
| `/resume [id]`, `/session [id]` | Open the session picker, or open a session by id; resumes replace the active session in place (single-session TUI, no tabs) |
| `/tree` (`Esc Esc`) | Inspect conversation branches and agent steps to rewind or edit without touching workspace files |
| `/fork`, `/clone` | Aliases: copy the full conversation tree (preserving the active leaf) into a new independent session, titled `copy: …`, and continue there without touching workspace files |
| `/plan` | Edit the session plan checklist |
| `/goal <what to reach>` | Work until the goal is reached, see [above](#work-toward-a-goal) |
| `/btw <question>` | Ask a side question without interrupting the turn, also while a command runs |
| `/compact [instructions]` | Summarize the older messages now, or when the running turn ends; the latest ones stay as they are. `lh` does it by itself when the context window fills up, also in the middle of a turn and before a message that would not fit. For a model whose provider names no window, `compaction.fallback_context_window` counts (`/config`, Models) |
| `/context` | Show how full the context window is and what fills it |
| `/copy` | Copy the last assistant message |
| `/export` | Export the session transcript as a Markdown file under `<LH_DATA_DIR>/exports/` by default |
| `/subtask [agent] [task]` | Delegate a task to a subagent |
| `/dynamic-workflow` | Run a deterministic [Lua](https://www.lua.org/) dynamic workflow over child sessions |
| `/reload` | Reload extensions, providers, skills, and extension config keys live; waits for a running turn, background command, subagent, side question or compaction to finish |
| `/skills` | Search the skills of the project, your own and the built-in ones; `Enter` puts one into the input line |
| `/<skill-name> [args]` | Invoke a skill directly from the composer or over ACP, appending arguments to the expanded prompt (`Tab` prefills) |
| `/help` | Show the read-only command and keybinding reference |

A message that starts with a path or a file name, such as `/etc/hosts`, is sent like any other. If a command does not exist or cannot run, its text is put back into the input. `↑` on the first line and `↓` on the last line step through the messages you sent in this session.

## Subagents and background commands

The model can start subagents, and so can you with `/subtask`. A resumed subagent continues its own stored conversation. Background subagents keep running when you interrupt the main turn. When one fails or is stopped, also by closing the session, the model is told how to resume it.

Running background commands and subagents are listed below the composer, and finished subagents are counted there. Press `Down` or click `tasks` to select one. `Enter` shows a command's output or opens a subagent's conversation read-only, `x` stops it, and `r` resumes a failed or interrupted subagent. The model is told when you stop something. Quitting stops everything still running; the first `Ctrl+C` tells you how many there are.

Changing the model or provider does not stop background commands or subagents.
