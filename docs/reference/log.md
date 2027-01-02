# Log

`lh` keeps a small log of errors and timings in `logs/log.db` in the [state directory](directories.md). It helps to find out why something failed or was slow. The log stays on your computer.

Your messages, commands, file contents and the output of tools are not stored. Keys and passwords in error messages are replaced with `[REDACTED]`. Of an error of a model service, only the kind, the HTTP status and the error code are stored, not its text, because services can quote your messages in it. Of an error in an extension, only the place in its code is stored.

## Reading it

It is an SQLite database, and any SQLite program can [read it while `lh` runs](directories.md#reading-the-databases):

```sh
sqlite3 -readonly ~/.local/state/lh/logs/log.db "SELECT component, event, message, times FROM errors ORDER BY last_at_ms DESC LIMIT 20"
```

Times ending in `_at_ms` and `hour_start_ms` are milliseconds since 1970 in UTC. `run_id` is the `id` in `program_runs`. New errors appear within about two seconds, everything else within a minute.

| Table | One row for |
|---|---|
| `program_runs` | Each start of `lh`: version, system, process number, start and end. `ended_at_ms` is empty while it runs and after a crash. `dropped_records` counts what could not be recorded |
| `errors` | Each different error of a run: `component` and `event` say where it happened, `details` holds more facts as JSON. `times` counts it, from `first_at_ms` to `last_at_ms` |
| `hourly_timings` | Each operation in an hour of a run: how often it ran (`times`), how often it failed (`failures`), and how long it took in total and at most, in microseconds |
| `slow_operations` | A single operation that took unusually long. `subject` is the tool or model |
| `cpu_profiles` | Each [CPU profile](#cpu-profiles) |

The operations are `program_start`, `turn`, `model_request`, `tool_call`, `context_assembly`, `compaction`, `session_write` and `draw_screen`.

## CPU profiles

If `lh` itself is slow or keeps a processor busy, record where the time goes: `/profile` in the terminal app records 30 seconds, `/profile 120` up to 300, and `lh exec --cpu-profile 120` the run until it ends or the time is over. Nothing is recorded otherwise. After the first profile, `lh` uses about 50 MB more memory until it ends. CPU profiles are not available on Windows.

The profile is a row in `cpu_profiles`. The column `stacks` holds one line for each call stack with the number of samples, which flame graph tools such as [speedscope](https://www.speedscope.app) and [inferno](https://github.com/jonhoo/inferno) read:

```sh
sqlite3 -readonly ~/.local/state/lh/logs/log.db "SELECT stacks FROM cpu_profiles ORDER BY id DESC LIMIT 1" > profile.folded
```

It contains names of functions in `lh`, never your data. Samples are taken 99 times for each second of CPU time, so a profile without samples means that `lh` was idle. Commands that `lh` starts are not included. Time in the operating system can show as `no stack`, and the innermost function counts for the one that called it. The last 10 profiles are kept, each up to 1 MiB; rare stacks beyond that are added up as `other`.

## Size

The log grows to at most 32 MiB, and recent entries wait in `log.db-wal` beside it. When it is full, the oldest rows are removed. Rows older than 30 days are removed too. You can delete these files at any time.

Earlier versions wrote a file `debug.jsonl` for each session. Such a file is removed together with its session.
