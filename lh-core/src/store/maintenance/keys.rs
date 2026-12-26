pub(crate) const MAX_UNUSED_OUTPUT_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub(crate) const GC_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
pub(crate) const ACTIVE_SANDBOXES_DIRECTORY: &str = "active-sandboxes";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoragePolicy {
    pub max_sessions_per_project: Option<u32>,
    pub max_session_age_days: Option<u32>,
    pub max_project_bytes: Option<u64>,
}
