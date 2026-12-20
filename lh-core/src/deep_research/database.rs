use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::{
    project_state::{
        deep_research_directory, deep_research_run_database, legacy_deep_research_run_database,
        project_agents_directory,
    },
    store::{TimestampMs, connect, ensure_schema_version},
};

use super::{
    error::DeepResearchError, orm, strings::OPERATION_INITIALIZE, types::DeepResearchRunId,
};

#[derive(Clone)]
pub struct DeepResearchDatabase {
    db: toasty::Db,
    path: PathBuf,
    run_id: DeepResearchRunId,
}

impl DeepResearchDatabase {
    pub(crate) fn new(db: toasty::Db, path: PathBuf, run_id: DeepResearchRunId) -> Self {
        Self { db, path, run_id }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn run_id(&self) -> &DeepResearchRunId {
        &self.run_id
    }

    pub(crate) fn db(&self) -> toasty::Db {
        self.db.clone()
    }
}

pub fn deep_research_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    orm::register(&mut set);
    set
}

pub async fn open_deep_research_database(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
) -> Result<DeepResearchDatabase, DeepResearchError> {
    migrate_deep_research_directory(workspace_root)?;
    let dir = deep_research_directory(workspace_root);
    std::fs::create_dir_all(&dir).map_err(|source| DeepResearchError::Io {
        path: dir.clone(),
        source,
    })?;
    let path = deep_research_run_database(workspace_root, run_id.as_str());
    let mut db = connect(&path, deep_research_models()).await?;
    ensure_schema(&mut db, &path).await?;
    Ok(DeepResearchDatabase::new(db, path, run_id.clone()))
}

pub async fn open_existing_deep_research_database(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
) -> Result<Option<DeepResearchDatabase>, DeepResearchError> {
    migrate_deep_research_directory(workspace_root)?;
    let canonical = deep_research_run_database(workspace_root, run_id.as_str());
    let legacy = legacy_deep_research_run_database(workspace_root, run_id.as_str());
    let path = if canonical.is_file() {
        canonical
    } else if legacy.is_file() {
        legacy
    } else {
        return Ok(None);
    };
    let mut db = connect(&path, deep_research_models()).await?;
    ensure_schema(&mut db, &path).await?;
    Ok(Some(DeepResearchDatabase::new(db, path, run_id.clone())))
}

fn migrate_deep_research_directory(workspace_root: &Path) -> Result<(), DeepResearchError> {
    let parent = project_agents_directory(workspace_root);
    crate::project_state::migrate_directory(&parent, "research", "deep_research").map_err(
        |source| DeepResearchError::Io {
            path: parent.join("research"),
            source,
        },
    )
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

pub fn generate_run_id(now: TimestampMs) -> DeepResearchRunId {
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let candidate = format!("deep-research-{}-{suffix}", now.0.max(0));
    match DeepResearchRunId::new(candidate) {
        Ok(id) => id,
        Err(_) => unreachable!(),
    }
}
