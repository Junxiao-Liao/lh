# lh Agent Guide

## Documentation

- `docs/` holds the user documentation and owns the description of commands, settings and storage. `README.md` only introduces `lh` and links to it; rules for contributors live in this file.
- Change the matching page of `docs/` together with the behavior it describes. Each page explains one thing completely and lies in the folder of its chapter; `docs/_config.yml` lists chapters and pages in order. GitHub Pages renders the plain Markdown with its built-in Jekyll and the layout in `docs/_layouts/`, so use no front matter, link to files outside `docs/` with full GitHub URLs, and write double braces as HTML entities.
- Every CLI command and subcommand must have thorough `-h`/`--help`.
- User-facing text lives in domain-split files under `lh-cli/locales/en/`.

## TUI Keyboard Navigation

- In overlays, pickers, and full-page setup, `Tab` / `Shift+Tab` switch top-level sections; they must not move list rows or enter/exit an inner pane.
- `Up` / `Down`, `PageUp` / `PageDown`, `Home`, and `End` navigate rows in the focused list; they must not switch top-level sections.
- `Left` / `Right` switch inner panes or step inline values; they must not switch top-level sections.
- `Enter` selects, edits, confirms, or activates the focused item. `Esc` cancels an active text edit, unwinds one layer, or closes the overlay.
- Settings and configuration overlays must not use explicit `Save` buttons or `"Discard unsaved changes?"` prompts: atomic toggles apply immediately, and multi-field or process-restarting overlays persist and apply valid edits together automatically on exit.
- Avoid meaningless `…` truncation in menus, popups, headers, forms, and status bars: size columns dynamically, wrap cleanly, or provide an explicit detail/expansion path.
- Do not use `[` / `]`, `Ctrl+Tab`, `Alt+1..3`, or `Ctrl+Enter` for overlay navigation. Inside text inputs and forms, `Up` / `Down` move between fields, `Left` / `Right` move the text cursor or action-button focus, `Enter` submits or advances, and `Esc` cancels the active edit or closes one layer.
- Keep keyboard footers short enough for an 80-column terminal, using the form `tab sections · ↑↓ move · ←→ pane/value · enter select · esc close` where those actions apply.

## Comments

- Do not write comments in Rust code (`//`, `/*`, `///`, `//!`, `#[doc = ...]`). Code itself is the comment.

## Testing and verification

- Do not write unit tests (`#[cfg(test)]`, `#[test]` under `src/`, or non-E2E test targets).
- Keep only core-feature binary E2E tests organized by feature under `e2e/tests/<feature>/` (with shared harness modules under `e2e/src/`); build `lh` first and drive the resolved binary through `lh-e2e`.
- Keep `e2e/tests/code_rules.rs` green alongside `cargo fmt --all -- --check` and strict `cargo clippy --locked --profile ci ... --all-targets -- -D warnings`.

## Architecture and style

### Strings & Prompts

- Keep user-facing UI, CLI, and error text out of inline code: use `rust-i18n` with domain-split files under `locales/en/` named `<domain>.en.toml` and per-module `strings.rs` key constants; format `Debug` values in Rust and pass `%{name}` (never `%{name:?}`).
- Keep model-facing text (system prompts, compaction/reviewer/apply templates, and tool plus parameter descriptions) in dedicated single-locale readable files under `lh-core/prompts/` (`*.md` for prompts, `tools/*.toml` for tool descriptions and parameter descriptions), embedded via `include_str!`. Never scatter prompt prose across `.rs` string literals or mix model-facing prompts into user-translatable locale tables: prompt prefixes must remain locale-invariant for prompt-cache stability.
- Tool argument validation rejects unknown keys by name, uses `ExecutionOutcome::Rejected` with exact plain-language reasons, and renders schema integer fields as `"type": "integer"`.

### Crates, Layering & Boundaries

- **Crates:** `lh-core` owns the engine (`pub(crate)` feature modules behind `lh-core/src/lib.rs` exposing `api::*` and `bootstrap`); `lh-cli` owns the TUI, `exec`, `acp`, and CLI (importing only `lh_core::api::*` and `lh_core::bootstrap`). VM-only Rust code lives under `#[cfg(feature = "sandbox")]`.
- **Acyclic downward layering:** `lh-core` modules follow strict downward tiers (`T0` foundation -> `T1` substrate -> `T2` capability -> `T3` session -> `T4` bootstrap) with zero upward edges and zero cycles; dependencies within a tier are allowed. `e2e/tests/code_rules/layering.rs` owns the module-to-tier table, so give every new top-level module a tier there.
- **Storage boundary:** `lh` never writes to `<workspace>/.agents/`; all state lives in the OS user directories described in `docs/reference/directories.md`, and code obtains every state path from `lh-core/src/project_state/`. Databases keep saved output and report files as paths relative to the project state directory; only `ProjectStatePaths::resolve_recorded_path` turns such a path into a real one, and it must do so before the path is shown to the model, the user or an editor. `.agents` path literals may appear only in `lh-core/src/project_state/legacy_read_only.rs`, and `.local/share/lh` literals only under `lh-core/src/project_state/roots/`.
- **Transactions & stdout hygiene:** raw `.transaction()` / `.transaction_builder()` / `BEGIN TRANSACTION` are forbidden outside `lh-core/src/store/` (use `store::begin_write_tx`, which enforces `TransactionMode::Immediate`). `eprintln!`, `println!`, and `dbg!` are forbidden in `lh-core`.
- **Host processes:** start every command or server that can outlive a call through `ProcessTree` in `lh-core/src/tools/host_processes/`, which stops the whole tree and records it so that the next start can clean up after a crash. Its `platform.rs` is the only place for OS-specific process control.
- **Disk safety:** direct filesystem writes (`fs::write`, `OpenOptions`, `File::create`, `tokio::fs::*`), raw `File::flush`/`sync_all`, and unmanaged `temp_dir` directory creation are restricted to explicit bounded-spool, atomic-write, rotated-sink, crash-log, and lock modules. SQLite connections must configure `journal_size_limit` and `wal_autocheckpoint`, call `wal_checkpoint(TRUNCATE)` on clean shutdown, and support `incremental_vacuum`.
- **Layout:** organize by feature (`mod.rs` as thin facade, job-named files, pure planning/validation separate from I/O, `strings.rs` key constants + ASCII domain-split `locales/en/<domain>.en.toml`). Keep production `.rs` files `<= 500` LOC, E2E `.rs` files `<= 600` LOC, and every directory under `src/` or `e2e/tests/` at `<= 18` `.rs` files. Avoid generic `util`/`utils`/`helper`/`helpers`/`common`/`misc`/`shared` modules.
- **Coding style & strict lints:** prefer functional style (pure boundaries, small total transforms, enums/newtypes, message-passing parallelism), minimal orthogonal files/functions (avoid unnecessary macros), and explicit plain-word names with no invented one-word domain terms. For cross-platform code, prefer crates, use `cfg!(...)` where portable, and put `#[cfg(...)]` only on whole items (never inside function bodies). `Cargo.toml`, `clippy.toml`, and `rustfmt.toml` enforce strict workspace lints (`unsafe_code = "forbid"`, `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `exit`, `dbg_macro`, `print_stdout`, `print_stderr`, complexity/size caps, and FP hygiene lints). Do not add blanket `#![allow(...)]` or `#[allow(clippy::...)]` sprawl in `src/`; use narrowly scoped `#[expect(..., reason = "...")]` only when unavoidable.
- **Database:** follow 3+ normal forms in Turso/Toasty; use the database only for storage and fetch, keeping all computation in Rust.
