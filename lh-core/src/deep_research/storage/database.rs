use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    project_state::{deep_research_directory, deep_research_run_database},
    store::{
        DatabaseUseLock, TimestampMs, checkpoint_wal_truncate, connect, ensure_schema_version,
    },
};

use crate::deep_research::{
    error::DeepResearchError, orm, strings::OPERATION_INITIALIZE, types::DeepResearchRunId,
};

#[derive(Clone)]
pub(crate) struct DeepResearchDatabase {
    db: toasty::Db,
    path: PathBuf,
    run_id: DeepResearchRunId,
}

impl DeepResearchDatabase {
    pub(crate) fn new(db: toasty::Db, path: PathBuf, run_id: DeepResearchRunId) -> Self {
        Self { db, path, run_id }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn run_id(&self) -> &DeepResearchRunId {
        &self.run_id
    }

    pub(crate) fn db(&self) -> toasty::Db {
        self.db.clone()
    }

    pub(crate) async fn checkpoint_wal_truncate(&self) {
        let mut db = self.db.clone();
        checkpoint_wal_truncate(&mut db).await;
    }
}

pub(crate) fn deep_research_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    orm::register(&mut set);
    set
}

pub(crate) fn lock_deep_research_run(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
) -> Result<DatabaseUseLock, DeepResearchError> {
    let dir = deep_research_directory(workspace_root);
    std::fs::create_dir_all(&dir).map_err(|source| DeepResearchError::Io { path: dir, source })?;
    let database = deep_research_run_database(workspace_root, run_id.as_str());
    DatabaseUseLock::try_acquire(&database)
        .map_err(|source| DeepResearchError::Io {
            path: DatabaseUseLock::path_for(&database),
            source,
        })?
        .ok_or_else(|| DeepResearchError::RunInUse {
            run_id: run_id.as_str().to_owned(),
        })
}

pub(crate) async fn open_deep_research_database(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
) -> Result<DeepResearchDatabase, DeepResearchError> {
    let path = deep_research_run_database(workspace_root, run_id.as_str());
    let mut db = connect(&path, deep_research_models()).await?;
    ensure_schema(&mut db, &path).await?;
    Ok(DeepResearchDatabase::new(db, path, run_id.clone()))
}

pub(crate) async fn open_existing_deep_research_database(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
) -> Result<Option<DeepResearchDatabase>, DeepResearchError> {
    let path = deep_research_run_database(workspace_root, run_id.as_str());
    if !path.is_file() {
        return Ok(None);
    }
    let mut db = connect(&path, deep_research_models()).await?;
    ensure_schema(&mut db, &path).await?;
    Ok(Some(DeepResearchDatabase::new(db, path, run_id.clone())))
}

async fn ensure_schema(db: &mut toasty::Db, path: &Path) -> Result<(), DeepResearchError> {
    let operation = t!(OPERATION_INITIALIZE).to_string();
    ensure_schema_version(
        db,
        path,
        &operation,
        crate::store::DbSchemaKind::DeepResearch,
    )
    .await?;
    Ok(())
}

pub(crate) fn generate_run_id(now: TimestampMs) -> DeepResearchRunId {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    let suffix = raw.get(..8).unwrap_or(raw.as_str());
    DeepResearchRunId::trusted(format!("deep-research-{}-{suffix}", now.0.max(0)))
}
