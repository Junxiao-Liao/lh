use std::path::Path;

use crate::{
    project_state::{deep_research_run_passages_directory, project_state_paths},
    store::{SpoolCap, write_bounded_file},
};

use crate::deep_research::{
    database::open_existing_deep_research_database,
    error::DeepResearchError,
    store::DeepResearchStore,
    types::{DeepResearchRunId, PassageId, PassageRecord, RetainedPassage},
};

pub(crate) fn write_passage_file(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
    passage_id: &PassageId,
    text: &str,
) -> Result<(), DeepResearchError> {
    let dir = deep_research_run_passages_directory(workspace_root, run_id.as_str());
    std::fs::create_dir_all(&dir).map_err(|source| DeepResearchError::Io {
        path: dir.clone(),
        source,
    })?;
    let path = dir.join(format!("{}.txt", passage_id.as_str()));
    if path.is_file() {
        return Ok(());
    }
    write_bounded_file(&path, text.as_bytes(), SpoolCap::passage())
        .map_err(|source| DeepResearchError::Io { path, source })?;
    Ok(())
}

pub(crate) fn read_passage_text(
    workspace_root: &Path,
    record: &PassageRecord,
) -> Result<String, DeepResearchError> {
    let path = project_state_paths(workspace_root).resolve_recorded_path(&record.file_rel_path);
    std::fs::read_to_string(&path).map_err(|source| DeepResearchError::Io { path, source })
}

pub(crate) async fn read_retained_passage(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
    passage_id: &PassageId,
) -> Result<RetainedPassage, DeepResearchError> {
    let Some(database) = open_existing_deep_research_database(workspace_root, run_id).await? else {
        return Err(DeepResearchError::RunNotFound {
            run_id: run_id.as_str().to_owned(),
        });
    };
    let store = DeepResearchStore::new(&database);
    let Some(record) = store.passage(passage_id).await? else {
        return Err(DeepResearchError::PassageNotFound {
            run_id: run_id.as_str().to_owned(),
            passage_id: passage_id.as_str().to_owned(),
        });
    };
    let text = read_passage_text(workspace_root, &record)?;
    Ok(RetainedPassage { record, text })
}
