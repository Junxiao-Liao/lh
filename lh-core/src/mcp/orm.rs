use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "mcp_servers"]
pub(super) struct McpServerRow {
    #[key]
    pub(super) name: String,
    pub(super) transport: String,
    pub(super) command: Option<String>,
    pub(super) args_json: Option<String>,
    pub(super) env_json: Option<String>,
    pub(super) cwd: Option<String>,
    pub(super) url: Option<String>,
    pub(super) headers_json: Option<String>,
    pub(super) enabled: bool,
    pub(super) idle_timeout_secs: i64,
    pub(super) description: Option<String>,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    McpServerRow::register(set);
}
