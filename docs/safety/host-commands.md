# Commands on your computer

Without a [sandbox](sandbox.md), commands run on your computer with your rights. MCP servers always do. `lh` keeps track of both, so that nothing keeps running unnoticed.

| What happens | Result |
|---|---|
| You quit `lh`, or close the terminal | Everything it started is stopped |
| You stop a command, or it takes too long | It is asked to exit, and killed after two seconds |
| `lh` crashes or is killed | The next start stops what is still running |
| `lh` was started with `nohup` | It goes on when the terminal closes |

## Processes started with &

A command can leave a process behind with `&`. Once the command has finished, `lh` no longer controls that process, and it keeps running after you quit. The exception is a process that still writes to the output of the command. Ask the model to use a [background command](../work/background-commands.md) instead.
