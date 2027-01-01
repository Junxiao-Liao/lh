# Install

`lh` is a single program without further requirements.

## Linux and macOS

```sh
curl -fsSL https://github.com/Junxiao-Liao/lh/releases/latest/download/install.sh | sh
```

## Windows

Needs PowerShell 7 or newer.

```powershell
irm https://github.com/Junxiao-Liao/lh/releases/latest/download/install.ps1 | iex
```

## The two variants

| Variant | Systems | Commands run |
|---|---|---|
| `slim` | Linux (x64 and ARM), macOS (Apple silicon), Windows (x64) | On your computer |
| `bundled` | Linux (x64) | In a [sandbox](../safety/sandbox.md) |

`lh` trusts the root certificates of your system. On a Linux system without any, it uses its built-in ones, unless `SSL_CERT_FILE` or `SSL_CERT_DIR` is set. Downloading the sandbox of `bundled` always needs the certificates of the system.

`lh --version` shows which one you have.

## Next

Go to your project folder, run `lh`, and follow [First start](first-start.md).
