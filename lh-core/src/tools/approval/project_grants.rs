use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use crate::{
    project_state::project_config_database,
    session_store::{
        GrantColumns, GrantId, GrantRow, TimestampMs, project_insert, project_list, project_revoke,
    },
};

use super::strings::{
    OPERATION_INITIALIZE, OPERATION_LIST_GRANTS, OPERATION_OPEN, OPERATION_RECORD_GRANT,
    OPERATION_REVOKE_GRANT, PROJECT_GRANT_DATABASE, PROJECT_GRANT_UNAVAILABLE,
};

pub struct ProjectGrantStore {
    database: PathBuf,
    db: Option<toasty::Db>,
}

impl ProjectGrantStore {
    pub fn new(workspace_root: &Path) -> Self {
        Self {
            database: project_config_database(workspace_root),
            db: None,
        }
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    pub async fn grants(&mut self) -> Result<Vec<GrantRow>, ProjectGrantError> {
        if !self.database.exists() {
            return Ok(Vec::new());
        }
        let database = self.database.clone();
        let db = self.connect().await?;
        project_list(db)
            .await
            .map_err(|source| database_error(&database, t!(OPERATION_LIST_GRANTS), source))
    }

    pub async fn record(
        &mut self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, ProjectGrantError> {
        let database = self.database.clone();
        let db = self.connect().await?;
        project_insert(db, columns, now)
            .await
            .map_err(|source| database_error(&database, t!(OPERATION_RECORD_GRANT), source))
    }

    pub async fn revoke(&mut self, id: GrantId) -> Result<(), ProjectGrantError> {
        if !self.database.exists() {
            return Ok(());
        }
        let database = self.database.clone();
        let db = self.connect().await?;
        project_revoke(db, id)
            .await
            .map_err(|source| database_error(&database, t!(OPERATION_REVOKE_GRANT), source))
    }

    async fn connect(&mut self) -> Result<&mut toasty::Db, ProjectGrantError> {
        if self.db.is_none() {
            let database = self.database.clone();
            let mut db = toasty::Db::builder()
                .models(crate::session_store::project_models())
                .build(toasty_driver_turso::Turso::file(&database))
                .await
                .map_err(|source| database_error(&database, t!(OPERATION_OPEN), source))?;
            crate::session_store::initialize_project_database(&mut db)
                .await
                .map_err(|source| database_error(&database, t!(OPERATION_INITIALIZE), source))?;
            self.db = Some(db);
        }
        self.db
            .as_mut()
            .ok_or_else(|| ProjectGrantError::Unavailable {
                path: self.database.clone(),
            })
    }
}

#[derive(Debug)]
pub enum ProjectGrantError {
    Database {
        path: PathBuf,
        operation: String,
        source: toasty::Error,
    },
    Unavailable {
        path: PathBuf,
    },
}

impl fmt::Display for ProjectGrantError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database {
                path,
                operation,
                source,
            } => write!(
                formatter,
                "{}",
                t!(
                    PROJECT_GRANT_DATABASE,
                    path = path.display(),
                    operation = operation.as_str(),
                    source = source
                )
            ),
            Self::Unavailable { path } => write!(
                formatter,
                "{}",
                t!(PROJECT_GRANT_UNAVAILABLE, path = path.display())
            ),
        }
    }
}

impl Error for ProjectGrantError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database { source, .. } => Some(source),
            Self::Unavailable { .. } => None,
        }
    }
}

fn database_error(
    path: &Path,
    operation: impl Into<String>,
    source: toasty::Error,
) -> ProjectGrantError {
    ProjectGrantError::Database {
        path: path.to_path_buf(),
        operation: operation.into(),
        source,
    }
}
