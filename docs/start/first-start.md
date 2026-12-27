# First start

Run `lh` in the folder of your project. The first time, it opens the setup screen.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/setup-light.webp">
  <img src="../images/setup-dark.webp" alt="The setup screen with provider, model and approval mode">
</picture>

| Row | What to do |
|---|---|
| Provider | Connect the service that runs the model, see [Providers](../models/providers.md) |
| Model | Choose a model, see [Choosing a model](../models/model.md) |
| Approval mode | `manual` asks before every edit and command, see [Approval modes](../safety/approval-modes.md) |
| Editing mode | Leave it as it is, see [Editing mode](../reference/editing-mode.md) |
| Extensions | Add your own; the official ones are already installed |

Then select `Start chatting` and type a task:

```text
the parser splits quoted arguments, please fix it and add a test
```

You can change all of this later in `/config`.

## The project folder

The project is the nearest folder upwards that contains an `AGENTS.md` file, or else the folder you started in. Settings, sessions and memory belong to it.

`lh` does not create files in your project. Its own data is in your [user directories](../reference/directories.md).
