# Update and remove

## Update

```sh
lh update
```

This installs the latest version of the same variant. The download is checked before it replaces the installed program; if anything fails, the old one stays. Your sessions, sign-ins, settings and own extensions stay too.

Official extensions are updated as well, except those you edited.

| Option | What it does |
|---|---|
| `--check` | Only says whether there is a newer version |
| `--version 0.8.0` | Installs this version |

## Remove

```sh
lh uninstall
```

This removes the program and its cache, and asks whether to delete your data too.

| Option | What it does |
|---|---|
| `--purge` | Also deletes sessions, sign-ins, settings and logs |
| `--yes` | Does not ask; keeps your data unless you add `--purge` |

Files in your projects are never touched.
