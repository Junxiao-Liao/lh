const RETIRED_KEY: &str = "storage.max_deep_research_runs_per_project";

pub(super) fn is_retired(key: &str) -> bool {
    key == RETIRED_KEY
}
