# lh Agent Guide

## Documentation

- Keep only `README.md` and `AGENTS.md` in this repository; do not add a `docs/` directory.
- Keep both files brief and synchronized with implemented behavior.
- Every CLI command and subcommand must have thorough `-h`/`--help`
- Text in `lh-cli/locales/en.toml`.

## TUI Keyboard Navigation

- In overlays, pickers, and full-page setup, `Tab` / `Shift+Tab` switch top-level sections; they must not move list rows or enter/exit an inner pane.
- `Up` / `Down`, `PageUp` / `PageDown`, `Home`, and `End` navigate rows in the focused list; they must not switch top-level sections.
- `Left` / `Right` switch inner panes or step inline values; they must not switch top-level sections.
- `Enter` selects, edits, confirms, or activates the focused item. `Esc` cancels, unwinds one layer, or closes without saving; it must never silently persist or overwrite settings.
- Do not use `[` / `]`, `Ctrl+Tab`, `Alt+1..3`, or `Ctrl+Enter` for overlay navigation. Inside text inputs and forms, `Up` / `Down` move between fields, `Left` / `Right` move the text cursor or action-button focus, `Enter` submits or advances, and `Esc` cancels without saving.
- Keep keyboard footers short enough for an 80-column terminal, using the form `tab sections · ↑↓ move · ←→ pane/value · enter select · esc close` where those actions apply.

## Comments

- Do not write comments in Rust code (`//`, `/*`, `///`, `//!`, `#[doc = ...]`). Code itself is the comment.

## Testing and verification

- Do not write unit tests (`#[cfg(test)]`, `#[test]` under `src/`, or non-E2E test targets).
- Keep only core-feature binary E2E tests under `e2e/tests/`; build `lh` first and drive the resolved binary through the shared `lh-e2e` harness.

## Architecture and style

- **Crates:** `lh-core` owns the engine (`pub(crate)` feature modules behind `lh-core/src/lib.rs` and `bootstrap.rs`); `lh-cli` owns the TUI, `exec`, `acp`, and CLI. VM-only Rust code lives under `#[cfg(feature = "sandbox")]`.
- **Layout:** organize by feature (`mod.rs` as thin facade, job-named files, pure planning/validation separate from I/O, `strings.rs` + ASCII `locales/en.toml`). Avoid generic `utils`/`helpers`/`common` modules.
- **Coding style:** prefer functional style (pure boundaries, small total transforms, enums/newtypes, message-passing parallelism), minimal orthogonal files/functions (avoid unnecessary macros), and explicit plain-word names with no invented one-word domain terms. For cross-platform code, prefer crates, use `cfg!(...)` where portable, and put `#[cfg(...)]` only on whole items (never inside function bodies). Workspace lints forbid `unsafe_code` across all targets and deny `unwrap_used` and `expect_used` in production code.
- **Database:** follow 3+ normal forms in Turso/Toasty; use the database only for storage and fetch, keeping all computation in Rust.
