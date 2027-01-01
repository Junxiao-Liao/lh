const RETIRED_PREFIXES: [&str; 2] = ["deep_research.", "debug_log."];
const RETIRED_KEY: &str = "storage.max_deep_research_runs_per_project";
const SANDBOX_PREFIX: &str = "sandbox.";

pub(super) fn is_known_without_effect(key: &str) -> bool {
    RETIRED_PREFIXES
        .iter()
        .any(|prefix| key.starts_with(prefix))
        || key == RETIRED_KEY
        || (cfg!(not(feature = "sandbox")) && key.starts_with(SANDBOX_PREFIX))
}
