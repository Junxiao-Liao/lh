#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "storage/ignored_settings.rs"]
mod ignored_settings;
#[path = "storage/migration.rs"]
mod migration;
#[path = "storage/migration_v1_fixture.rs"]
mod migration_v1_fixture;
#[path = "storage/migration_v4.rs"]
mod migration_v4;
#[path = "storage/no_agents_write.rs"]
mod no_agents_write;
#[path = "storage/old_research_runs.rs"]
mod old_research_runs;
#[path = "storage/project_import.rs"]
mod project_import;
#[path = "storage/retired_keys.rs"]
mod retired_keys;
#[path = "storage/ro_agents_compat.rs"]
mod ro_agents_compat;
#[path = "storage/saved_theme.rs"]
mod saved_theme;
#[path = "storage/user_dirs.rs"]
mod user_dirs;
#[path = "storage/user_state_upgrade.rs"]
mod user_state_upgrade;
