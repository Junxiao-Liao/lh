# Resume

`/resume` lists the saved sessions of the project, the latest first. Type to search, and press `Enter` to open one.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/resume-light.webp">
  <img src="../images/resume-dark.webp" alt="The list of saved sessions">
</picture>

The ID of the selected session is shown below the list. `/resume <id>` opens it directly.

## From the shell

```sh
lh resume           # choose from the list
lh resume --last    # the latest one
lh resume <id>
```

A session can only be open in one `lh` at a time. One that is open elsewhere is marked `busy in another lh`.
