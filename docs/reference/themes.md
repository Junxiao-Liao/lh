# Themes

Choose the colors in `/config`, Appearance.

| Theme | |
|---|---|
| `auto` | Follows the terminal |
| `dark`, `light` | For dark and light terminals |
| `high-contrast` | Stronger colors |
| `16-color` | Only the colors of the terminal itself |

## Your own theme

Save a file such as `sea.toml` in `global/themes` of the [data directory](directories.md):

```toml
text = "#d8dee9"
text-strong = "#eceff4"
accent = "#88c0d0"
error = "#bf616a"
```

These names exist: `text`, `text-strong`, `text-muted`, `text-faint`, `accent`, `success`, `warning`, `error`, `diff-add`, `diff-remove`, `surface`, `surface-raised`, `border`, `border-focus`. A name you leave out keeps its default color.
