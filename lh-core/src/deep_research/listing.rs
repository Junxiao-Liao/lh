use std::path::Path;

use crate::project_state::{deep_research_directory, legacy_deep_research_directory};

use super::{
    database::open_existing_deep_research_database,
    store::DeepResearchStore,
    types::{DeepResearchListing, DeepResearchRunId},
};

pub async fn list_deep_research_runs(workspace_root: &Path) -> Vec<DeepResearchListing> {
    let parent = crate::project_state::project_agents_directory(workspace_root);
    let _ = crate::project_state::migrate_directory(&parent, "research", "deep_research");
    let mut listings = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for directory in [
        deep_research_directory(workspace_root),
        legacy_deep_research_directory(workspace_root),
    ] {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("db") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !seen.insert(stem.to_owned()) {
                continue;
            }
            let Ok(run_id) = DeepResearchRunId::new(stem) else {
                continue;
            };
            let Ok(Some(database)) =
                open_existing_deep_research_database(workspace_root, &run_id).await
            else {
                continue;
            };
            let store = DeepResearchStore::new(&database);
            if let Ok(Some(record)) = store.run().await {
                listings.push(DeepResearchListing {
                    run_id: record.run_id,
                    question: record.question,
                    depth: record.depth,
                    state: record.state,
                    stop_reason: record.stop_reason,
                    updated_at: record.updated_at,
                });
            }
        }
    }
    listings.sort_by(|left, right| {
        right
            .updated_at
            .0
            .cmp(&left.updated_at.0)
            .then_with(|| left.run_id.as_str().cmp(right.run_id.as_str()))
    });
    listings
}
