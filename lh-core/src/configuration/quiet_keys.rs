const RETIRED_PREFIX: &str = "deep_research.";
const RETIRED_KEY: &str = "storage.max_deep_research_runs_per_project";
const SANDBOX_PREFIX: &str = "sandbox.";

pub(super) fn is_known_without_effect(key: &str) -> bool {
    key.starts_with(RETIRED_PREFIX)
        || key == RETIRED_KEY
        || (cfg!(not(feature = "sandbox")) && key.starts_with(SANDBOX_PREFIX))
}
