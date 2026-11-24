use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    project_state::{research_directory, research_run_database},
    store::{DatabaseError, TimestampMs, connect, failure},
};

use super::{
    error::ResearchError,
    orm::{self, ResearchRunRow},
    strings::OPERATION_INITIALIZE,
    types::ResearchRunId,
};

#[derive(Clone)]
pub struct ResearchDatabase {
    db: toasty::Db,
    path: PathBuf,
    run_id: ResearchRunId,
}

impl ResearchDatabase {
    pub(crate) fn new(db: toasty::Db, path: PathBuf, run_id: ResearchRunId) -> Self {
        Self { db, path, run_id }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn run_id(&self) -> &ResearchRunId {
        &self.run_id
    }

    pub(crate) fn db(&self) -> toasty::Db {
        self.db.clone()
    }
}

pub fn research_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    orm::register(&mut set);
    set
}

pub async fn open_research_database(
    workspace_root: &Path,
    run_id: &ResearchRunId,
) -> Result<ResearchDatabase, ResearchError> {
    let dir = research_directory(workspace_root);
    std::fs::create_dir_all(&dir).map_err(|source| ResearchError::Io {
        path: dir.clone(),
        source,
    })?;
    let path = research_run_database(workspace_root, run_id.as_str());
    let mut db = connect(&path, research_models()).await?;
    ensure_schema(&mut db, &path).await?;
    Ok(ResearchDatabase::new(db, path, run_id.clone()))
}

pub async fn open_existing_research_database(
    workspace_root: &Path,
    run_id: &ResearchRunId,
) -> Result<Option<ResearchDatabase>, ResearchError> {
    let path = research_run_database(workspace_root, run_id.as_str());
    if !path.is_file() {
        return Ok(None);
    }
    let db = connect(&path, research_models()).await?;
    Ok(Some(ResearchDatabase::new(db, path, run_id.clone())))
}

async fn ensure_schema(db: &mut toasty::Db, path: &Path) -> Result<(), ResearchError> {
    if ResearchRunRow::all().exec(db).await.is_ok() {
        return Ok(());
    }
    let operation = t!(OPERATION_INITIALIZE).to_string();
    db.push_schema()
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    Ok(())
}

pub fn generate_run_id(now: TimestampMs) -> ResearchRunId {
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let candidate = format!("research-{}-{suffix}", now.0.max(0));
    match ResearchRunId::new(candidate) {
        Ok(id) => id,
        Err(_) => unreachable!(),
    }
}
