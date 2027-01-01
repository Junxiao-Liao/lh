# Log

`lh` keeps a small log of errors and timings in `logs/log.db` in the [state directory](directories.md). It helps to find out why something failed or was slow. The log stays on your computer.

It is an SQLite database. Open it with any SQLite program:

```sh
sqlite3 ~/.local/state/lh/logs/log.db "SELECT component, event, message, times FROM errors ORDER BY last_at_ms DESC LIMIT 20"
```

| Table | Contents |
|---|---|
| `program_runs` | Each start of `lh` with its version. `ended_at_ms` is empty while it runs and after a crash |
| `errors` | Error messages. The same error in one run is one row, and `times` counts it |
| `hourly_timings` | How often each operation ran in an hour, how long it took in total and at most, in microseconds |
| `slow_operations` | Single operations that took unusually long |
| `cpu_profiles` | Recorded CPU profiles |

Your messages, commands, file contents and the output of tools are not stored. Keys and passwords in error messages are replaced with `[REDACTED]`. An error message of a model service is stored as the service sent it, up to 512 characters.

The log grows to at most 32 MiB, and recent entries wait in `log.db-wal` beside it. When it is full, the oldest rows are removed. Rows older than 30 days are removed too. You can delete these files at any time.

Earlier versions wrote a file `debug.jsonl` for each session. Such a file is removed together with its session.
