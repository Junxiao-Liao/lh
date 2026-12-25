const RETIRED_PREFIX: &str = "deep_research.";
const RETIRED_KEY: &str = "storage.max_deep_research_runs_per_project";

pub(super) fn is_retired(key: &str) -> bool {
    key.starts_with(RETIRED_PREFIX) || key == RETIRED_KEY
}
