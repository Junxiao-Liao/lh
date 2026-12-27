# Context window

The context window is the amount of text a model can take in at once, measured in tokens. It holds the instructions, the conversation, and everything the tools returned.

`/context` shows how full it is and what fills it. The status line shows the same as `ctx`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/context-light.webp">
  <img src="../images/context-dark.webp" alt="What fills the context window">
</picture>

## Compaction

When the window is nearly full, `lh` replaces the older part of the conversation with a summary and goes on. The latest messages stay word for word. This also happens in the middle of a turn, and before a message that would not fit.

You can do it yourself, with a hint about what matters:

```text
/compact keep the list of failing tests
```

The summary only affects what the model sees. The whole conversation stays in the session, and you can go back to it with [`/tree`](../sessions/tree.md).

## If the size is unknown

Some providers do not say how large the window is. `lh` then assumes 128,000 tokens. Change the number in `/config`, Models, `If unknown`.
