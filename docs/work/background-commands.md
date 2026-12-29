# Background commands

A command can run in the background while the model goes on, for example a development server or a long build. The model is told when it ends.

## Moving one there

The model decides this when it starts a command. When you are waiting for a long one, press `Ctrl+B` to move it to the background.

In the terminal app a command that has run for 2 minutes is moved there by itself. In [clients](../clients/acp.md) and [scripts](../clients/exec.md) it is stopped after 5 minutes instead, and the model sees its output so far and can start it in the background. Change this limit in `/config`, Models, `Commands stop after`. A command for which the model has named a time limit keeps that limit.

## Watching and stopping

Running commands are listed under the input. Press `↓` in an empty input to go there.

| Key | What it does |
|---|---|
| `Enter` | Shows the output, and follows it while the command runs |
| `x` | Stops it; the model is told |

Up to 8 commands can run in the background at once.

## When you quit

All of them are stopped. See [Commands on your computer](../safety/host-commands.md) for the exceptions.
