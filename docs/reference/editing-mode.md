# Editing mode

The editing mode is the way in which the model describes a change to a file. Choose it in `/config`, Editing. The default works well with all current models; try another one if a model often fails to edit.

| Mode | How a change is described |
|---|---|
| `exact` | The old text and the new text. The default |
| `hashline` | Line numbers with a checksum, which is shorter for large changes |
| `search_replace` | Blocks with SEARCH and REPLACE |
| `patch` | A unified diff |
| `lazy` | A sketch of the new file, which a second model merges into it. Choose that model in `/config`, Models, `Edit apply` |
