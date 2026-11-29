# lh Agent Guide

## Documentation

- Keep only `README.md` and `AGENTS.md` in this repository; do not add a `docs/` directory.
- Keep both files brief and synchronized with implemented behavior.
- Every CLI command and subcommand must have thorough `-h`/`--help`
- Text in `lh-cli/locales/en.toml`.

## Comments

- Do not write comments in Rust code (`//`, `/*`, `///`, `//!`, `#[doc = ...]`). Code itself is the comment.

## Testing and verification

- Do not write unit tests (`#[cfg(test)]`, `#[test]` under `src/`, or non-E2E test targets).
- Keep only core-feature binary E2E tests under `lh-cli/tests/` (driving `CARGO_BIN_EXE_lh`).

## Architecture and style

- **Crates:** `lh-core` owns the engine (`pub(crate)` feature modules behind `lh-core/src/lib.rs` and `bootstrap.rs`); `lh-cli` owns the TUI, `exec`, `acp`, and CLI. VM-only Rust code lives under `#[cfg(feature = "sandbox")]`.
- **Layout:** organize by feature (`mod.rs` as thin facade, job-named files, pure planning/validation separate from I/O, `strings.rs` + ASCII `locales/en.toml`). Avoid generic `utils`/`helpers`/`common` modules.
- **Coding style:** prefer functional style (pure boundaries, small total transforms, enums/newtypes, message-passing parallelism), minimal orthogonal files/functions (avoid unnecessary macros), and explicit plain-word names with no invented one-word domain terms. For cross-platform code, prefer crates, use `cfg!(...)` where portable, and put `#[cfg(...)]` only on whole items (never inside function bodies). Workspace lints forbid `unsafe_code` across all targets and deny `unwrap_used` and `expect_used` in production code.
- **Database:** follow 3+ normal forms in Turso/Toasty; use the database only for storage and fetch, keeping all computation in Rust.
