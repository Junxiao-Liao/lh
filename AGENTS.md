# lh Agent Guide

What holds only for `lh`. The rules shared with `acpc` (git, comments, tests, strings, coding style, keyboard, wording) are in `AGENTS.md` of the `lh-dev` workspace, which contains this repository.

## Documentation

- `docs/` holds the user documentation and owns the description of commands, settings and storage. `README.md` only introduces `lh` and links to it; rules for contributors live in this file.
- Change the matching page of `docs/` together with the behavior it describes. Each page explains one thing completely and lies in the folder of its chapter; `docs/_config.yml` lists chapters and pages in order. GitHub Pages renders the plain Markdown with its built-in Jekyll and the layout in `docs/_layouts/`, so use no front matter, link to files outside `docs/` with full GitHub URLs, and write double braces as HTML entities.
- Every CLI command and subcommand must have thorough `-h`/`--help`.

## Testing

- E2E tests lie in `e2e/tests/e2e/<feature>/` and are one test program, their shared harness in `e2e/src/`. Build `lh` first; `lh-e2e` drives the resolved binary.
- Keep `e2e/tests/e2e/code_rules.rs` green; it enforces most of the rules below. Lint with `cargo clippy --locked --profile ci ... --all-targets -- -D warnings`.

## Strings and prompts

- User-facing text lies in `lh-cli/locales/en/` and `lh-core/locales/en/`. Format `Debug` values in Rust and pass `%{name}`, never `%{name:?}`.
- Model-facing text lies in `lh-core/prompts/`, descriptions of tools and their parameters in `tools/*.toml`. It never goes into the translatable locale tables.
- Tool argument validation rejects unknown keys by name, uses `ExecutionOutcome::Rejected` with exact plain-language reasons, and renders schema integer fields as `"type": "integer"`.

## Architecture

- **Crates:** `lh-core` owns the engine (`pub(crate)` feature modules behind `lh-core/src/lib.rs` exposing `api::*` and `bootstrap`); `lh-cli` owns the TUI, `exec`, `acp`, and CLI (importing only `lh_core::api::*` and `lh_core::bootstrap`). VM-only Rust code lives under `#[cfg(feature = "sandbox")]`.
- **Acyclic downward layering:** `lh-core` modules follow strict downward tiers (`T0` foundation -> `T1` substrate -> `T2` capability -> `T3` session -> `T4` bootstrap) with zero upward edges and zero cycles; dependencies within a tier are allowed. `e2e/tests/e2e/code_rules/layering.rs` owns the module-to-tier table, so give every new top-level module a tier there.
- **Storage boundary:** `lh` never writes to `<workspace>/.agents/`; all state lives in the OS user directories described in `docs/reference/directories.md`, and code obtains every state path from `lh-core/src/project_state/`. Databases keep saved output and report files as paths relative to the project state directory; only `ProjectStatePaths::resolve_recorded_path` turns such a path into a real one, and it must do so before the path is shown to the model, the user or an editor. `.agents` path literals may appear only in `lh-core/src/project_state/legacy_read_only.rs`, and `.local/share/lh` literals only under `lh-core/src/project_state/roots/`.
- **Transactions & stdout hygiene:** raw `.transaction()` / `.transaction_builder()` / `BEGIN TRANSACTION` are forbidden outside `lh-core/src/store/` (use `store::begin_write_tx`, which enforces `TransactionMode::Immediate`). `eprintln!`, `println!`, and `dbg!` are forbidden in `lh-core`.
- **Host processes:** start every command or server that can outlive a call through `ProcessTree` in `lh-core/src/tools/host_processes/`, which stops the whole tree and records it so that the next start can clean up after a crash. Its `platform.rs` is the only place for OS-specific process control.
- **Disk safety:** direct filesystem writes (`fs::write`, `OpenOptions`, `File::create`, `tokio::fs::*`), raw `File::flush`/`sync_all`, and unmanaged `temp_dir` directory creation are restricted to explicit bounded-spool, atomic-write, private-file, crash-log, and lock modules. SQLite connections must configure `journal_size_limit` and `wal_autocheckpoint`, and call `wal_checkpoint(TRUNCATE)` on clean shutdown.
- **Log:** `diagnostics` counts timings in memory and queues errors and slow operations without waiting; only `log_database` writes `logs/log.db`, from its own thread, at most once a minute or within two seconds of an error, and not at all when nothing is new. Record an operation in one place with `record_named_operation` or `record_operation`, and an error with `ErrorRecord`. Store names, counts and durations, never messages, prompts, commands, paths, tool arguments or results. CPU profiles come from `pprof` through frame pointers; `cpu_profile/sampling` is the only place for it, and nothing of it runs while no profile is taken. A log that cannot be written never fails or delays the program.
- **Files:** `mod.rs` is a thin facade over job-named files, and pure planning and validation are separate from I/O. Production `.rs` files have at most 500 lines, E2E files 600, and a directory under `src/` or `e2e/tests/e2e/` at most 18 `.rs` files. No generic `util`/`utils`/`helper`/`helpers`/`common`/`misc`/`shared` modules.
- **Platform code:** use `cfg!(...)` where portable, and put `#[cfg(...)]` only on whole items, never inside function bodies.
- **Linux builds:** `slim` is linked statically with musl and uses mimalloc, because the allocator of musl is slow; `lh-cli/native/copy_memory.c` replaces its slow x86_64 memory copy. `bundled` is built in a glibc 2.28 container by `scripts/ci/build_bundled_for_glibc_2_28.sh`, the version its sandbox runtime needs. Release archives keep `linux-gnu` in their names, because installed versions and `install.sh` look for those names. Release builds keep function names and frame pointers for CPU profiles.
- **HTTP clients:** create every `reqwest` client through `build_http_client`, which uses the built-in root certificates on a Linux system that has none.
- **Lints:** `Cargo.toml`, `clippy.toml` and `rustfmt.toml` own the lint setup. No blanket `#![allow(...)]` or scattered `#[allow(clippy::...)]` in `src/`; use a narrow `#[expect(..., reason = "...")]` only when unavoidable.
