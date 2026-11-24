use std::path::Path;

use crate::project_state::research_directory;

use super::{
    database::open_existing_research_database,
    store::ResearchStore,
    types::{ResearchListing, ResearchRunId},
};

pub async fn list_research_runs(workspace_root: &Path) -> Vec<ResearchListing> {
    let directory = research_directory(workspace_root);
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut listings = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("db") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Ok(run_id) = ResearchRunId::new(stem) else {
            continue;
        };
        let Ok(Some(database)) = open_existing_research_database(workspace_root, &run_id).await
        else {
            continue;
        };
        let store = ResearchStore::new(&database);
        if let Ok(Some(record)) = store.run().await {
            listings.push(ResearchListing {
                run_id: record.run_id,
                question: record.question,
                depth: record.depth,
                state: record.state,
                stop_reason: record.stop_reason,
                updated_at: record.updated_at,
            });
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
