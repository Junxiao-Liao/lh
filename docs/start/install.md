# Install

`lh` is a single program. Only the `bundled` variant has further requirements, listed [below](#the-two-variants).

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
| `slim` | Any Linux (x64 and ARM), macOS (Apple silicon), Windows (x64) | On your computer |
| `bundled` | Linux (x64) with glibc 2.28 or newer and KVM, such as Debian 11, Ubuntu 20.04 or Rocky Linux 8 | In a [sandbox](../safety/sandbox.md) |

On Linux, `slim` is linked statically: it needs no system libraries, so it also runs on Alpine. It looks up host names with DNS and `/etc/hosts` only, so names that a system plugin provides, such as those ending in `.local`, are not found.

`lh` trusts the root certificates of your system. On a Linux system without any, it uses its built-in ones, unless `SSL_CERT_FILE` or `SSL_CERT_DIR` is set. Downloading the sandbox of `bundled` always needs the certificates of the system.

`lh --version` shows which one you have.

## Next

Go to your project folder, run `lh`, and follow [First start](first-start.md).
