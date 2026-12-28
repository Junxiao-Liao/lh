# Sandbox

The sandbox runs shell commands in a small virtual machine instead of on your computer. It is part of the `bundled` variant for Linux on x64 and needs KVM. It uses [microsandbox](https://github.com/microsandbox/microsandbox).

## What a command sees

| | In the sandbox |
|---|---|
| Your project | Yes, and it can change it |
| Other files | Only paths you allowed, read-only |
| Your keys and the data of `lh` | No |
| Network | Only hosts you allowed; in `yolo` mode everything |

When a command needs a host that is not allowed, `lh` asks. A new permission starts a new sandbox, in which `/tmp` and installed packages of the old one are missing.

## Setup

The installer downloads what is needed. To do it later:

```sh
lh sandbox setup
```

`--image <ref>` uses another image. The default is a Debian image with Python and common tools.

## In the home directory

If the project contains the data of `lh`, as your home directory does, those directories are empty and read-only in the sandbox, and `sudo` and Docker do not work there. `lh` refuses to start a sandbox for a project inside its own data.
