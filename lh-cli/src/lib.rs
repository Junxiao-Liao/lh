#[cfg(not(any(feature = "bundled", feature = "slim")))]
compile_error!("select a release variant: --features bundled or --features slim");
#[cfg(all(feature = "bundled", feature = "slim"))]
compile_error!("the bundled and slim release variants are mutually exclusive");
#[cfg(all(feature = "bundled", not(target_os = "linux")))]
compile_error!(
    "the bundled release variant is supported on Linux only; build with --features slim"
);

rust_i18n::i18n!("locales");

pub mod acp;
pub mod app;
pub mod approval;
pub mod btw;
pub mod cli;
pub mod cli_ui;
pub mod command_failure;
pub mod commands;
pub mod composer;
pub mod config;
pub mod context;
pub mod cpu_profile;
pub mod diff;
pub mod dynamic_workflows;
pub mod engine;
pub mod exec;
pub mod ext;
pub mod extension_setup;
pub mod fuzzy;
pub mod goal;
pub mod help;
pub mod interrupt;
pub mod keymap;
pub mod layout;
pub mod login;
pub mod models;
pub mod modes;
pub mod onboarding;
pub mod paths;
pub mod plans;
pub mod question;
pub mod render;
pub mod sandbox_setup;
mod search_list;
pub mod selection;
pub mod sessions;
mod shutdown_signal;
pub mod skills;
pub mod startup;
pub mod status_line;
mod storage_cleanup;
pub mod storage_cmd;
pub mod strings;
pub mod subtask;
pub mod tasks;
pub mod terminal;
pub mod theme;
pub mod transcript;
pub mod tree;
pub mod ui;
pub mod ultracode;
pub mod update;
pub mod user_requests;
