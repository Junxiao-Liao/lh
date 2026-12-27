# Approvals and sandbox

## Approvals

| Mode | What runs without asking |
|---|---|
| `manual` | Reading files in the project. Every edit and command asks, and nothing is remembered |
| `allow_edits` | Also edits. Risky commands and network access ask |
| `auto` | Edits and commands. Risky network access asks |
| `more_auto` | Edits and sandboxed commands. Anything else asks if it is risky |
| `yolo` | Everything |

Set the mode in `/config` under Approvals, per project or globally. Remembered approvals are listed there and can be revoked.

## Commands in a microVM

The `bundled` build for Linux can run shell commands inside a [microsandbox](https://github.com/microsandbox/microsandbox) microVM, with `lh` state kept outside the guest, no host credentials, and mediated egress. When the workspace contains the data, configuration, state or cache directory of `lh`, as the home directory does, those directories are empty and read-only in the guest, where `sudo` and Docker then do not work; a workspace inside one of them is refused.

The installer sets this up if the machine supports it; you can also run `lh sandbox setup` later. The `slim` builds always run commands on the host.

## What runs on the host

Commands and MCP servers that `lh` started on the host stop when it exits, including when the terminal it prints to is closed or it is asked to terminate. A run started with `nohup` keeps going after its terminal is closed. A process that a finished command left behind with `&` is no longer under the control of `lh`: it keeps running after `lh` exits, unless it still writes to the output of that command. On Linux and macOS a command that is cancelled, times out or outlives `lh` is first asked to exit and is killed after two seconds. If `lh` is killed or crashes instead, the next start of `lh` finds the recorded processes and stops the ones still running.

## Where data lives

Settings, credentials and sessions are stored in [your user directories](reference.md#state-and-storage), not in the project.
