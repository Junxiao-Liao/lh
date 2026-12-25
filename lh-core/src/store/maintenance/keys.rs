pub(crate) const DEFAULT_MAX_SESSIONS_PER_PROJECT: u32 = 100;
pub(crate) const DEFAULT_MAX_SESSION_AGE_DAYS: u32 = 90;
pub(crate) const DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT: u32 = 20;
pub(crate) const DEFAULT_MAX_PROJECT_BYTES: u64 = 512 * 1024 * 1024;
pub(crate) const GC_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
pub(crate) const ACTIVE_SANDBOXES_DIRECTORY: &str = "active-sandboxes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoragePolicy {
    pub max_sessions_per_project: u32,
    pub max_session_age_days: u32,
    pub max_deep_research_runs_per_project: u32,
    pub max_project_bytes: u64,
}

impl Default for StoragePolicy {
    fn default() -> Self {
        Self {
            max_sessions_per_project: DEFAULT_MAX_SESSIONS_PER_PROJECT,
            max_session_age_days: DEFAULT_MAX_SESSION_AGE_DAYS,
            max_deep_research_runs_per_project: DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT,
            max_project_bytes: DEFAULT_MAX_PROJECT_BYTES,
        }
    }
}
