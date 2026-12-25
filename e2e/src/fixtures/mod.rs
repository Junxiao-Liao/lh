mod command_mock;
mod config;
mod db;
mod history;
mod mcp_mock;
mod web_mock;
mod workspace;

pub use self::command_mock::MockOutputCommand;
pub use self::config::SessionSnapshot;
pub use self::db::{
    consistent, execute_statements, execute_statements_without_checkpoint, graph_signature,
    query_count, query_i64s, query_strings, recreate_table_with_legacy_variants, turn_boundaries,
    user_texts, user_version, wait_for_child_session_id, wait_for_new_session_id,
    wait_for_project_config_condition, wait_for_project_config_value, wait_for_session_snapshot,
};
pub use self::history::{days_ago_ms, hours_ago_ms};
pub use self::mcp_mock::{ConnectionLoss, MockMcpHttpServer, write_mock_mcp_stdio_script};
pub use self::web_mock::{MockWebBackendServer, WebReply, WebRequest};
pub use self::workspace::{
    DEFAULT_ENABLED_OFFICIAL, OFFICIAL_EXTENSION_NAMES, OPT_IN_OFFICIAL, TestFixture,
    apply_isolated_env_std, apply_isolated_env_tokio, isolated_env_pairs, isolated_env_removals,
    user_state_roots_for_home,
};

pub type AcpFixture = TestFixture;
pub type CoreFixture = TestFixture;
pub type ExecFixture = TestFixture;
