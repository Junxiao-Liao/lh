//! The `lh` terminal frontend. This crate owns the human-facing surfaces — the
//! full-screen TUI and its input, rendering and command surfaces — and relies
//! on `lh-core` for every engine mechanism.

#[cfg(not(any(feature = "bundled", feature = "slim")))]
compile_error!("select a release variant: --features bundled or --features slim");
#[cfg(all(feature = "bundled", feature = "slim"))]
compile_error!("the bundled and slim release variants are mutually exclusive");
#[cfg(all(feature = "bundled", not(target_os = "linux")))]
compile_error!("the bundled release variant is supported on Linux only; build with --features slim");

rust_i18n::i18n!("locales");

pub mod acp;
pub mod app;
pub mod approval;
pub mod btw;
pub mod commands;
pub mod composer;
pub mod config;
pub mod context;
pub mod diff;
pub mod engine;
pub mod exec;
pub mod ext;
pub mod help;
pub mod keymap;
pub mod layout;
pub mod login;
pub mod models;
pub mod modes;
pub mod notifications;
pub mod paths;
pub mod plans;
pub mod render;
pub mod research;
pub mod selection;
pub mod sessions;
pub mod subtask;
pub mod startup;
pub mod status_line;
pub mod strings;
pub mod tasks;
pub mod terminal;
pub mod theme;
pub mod transcript;
pub mod workflows;

#[cfg(test)]
mod tests {
    #[test]
    fn every_catalog_key_resolves() {
        use rust_i18n::t;

        for line in include_str!("../locales/en.toml").lines() {
            let Some(rest) = line.strip_prefix('"') else {
                continue;
            };
            let Some(key) = rest.split('"').next() else {
                continue;
            };
            assert_ne!(&*t!(key), key, "catalog key {key} does not resolve");
        }
    }
}