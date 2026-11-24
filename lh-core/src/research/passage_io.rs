use std::path::Path;

use crate::project_state::{research_run_passages_directory, write_atomic};

use super::{
    database::open_existing_research_database,
    error::ResearchError,
    store::ResearchStore,
    types::{PassageId, PassageRecord, ResearchRunId, RetainedPassage},
};

pub fn write_passage_file(
    workspace_root: &Path,
    run_id: &ResearchRunId,
    passage_id: &PassageId,
    text: &str,
) -> Result<(), ResearchError> {
    let dir = research_run_passages_directory(workspace_root, run_id.as_str());
    std::fs::create_dir_all(&dir).map_err(|source| ResearchError::Io {
        path: dir.clone(),
        source,
    })?;
    let path = dir.join(format!("{}.txt", passage_id.as_str()));
    if path.is_file() {
        return Ok(());
    }
    write_atomic(&path, text.as_bytes()).map_err(|source| ResearchError::Io { path, source })?;
    Ok(())
}

pub fn read_passage_text(
    workspace_root: &Path,
    record: &PassageRecord,
) -> Result<String, ResearchError> {
    let path = workspace_root.join(&record.file_rel_path);
    std::fs::read_to_string(&path).map_err(|source| ResearchError::Io { path, source })
}

pub async fn read_retained_passage(
    workspace_root: &Path,
    run_id: &ResearchRunId,
    passage_id: &PassageId,
) -> Result<RetainedPassage, ResearchError> {
    let Some(database) = open_existing_research_database(workspace_root, run_id).await? else {
        return Err(ResearchError::RunNotFound {
            run_id: run_id.as_str().to_owned(),
        });
    };
    let store = ResearchStore::new(&database);
    let Some(record) = store.passage(passage_id).await? else {
        return Err(ResearchError::PassageNotFound {
            run_id: run_id.as_str().to_owned(),
            passage_id: passage_id.as_str().to_owned(),
        });
    };
    let text = read_passage_text(workspace_root, &record)?;
    Ok(RetainedPassage { record, text })
}
