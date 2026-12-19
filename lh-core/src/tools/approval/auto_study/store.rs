use rust_i18n::t;

use super::{
    orm::{AutoStudyChoiceRow, AutoStudyRow},
    types::{AutoStudy, AutoStudyError},
};
use crate::{
    store::{LazyDatabase, TimestampMs, failure},
    tools::approval::strings::{AUTO_STUDY_READ, AUTO_STUDY_RECORD},
};

const PROJECT_SCOPE: &str = "project";

#[derive(Clone)]
pub struct AutoStudyStore {
    database: LazyDatabase,
}

impl AutoStudyStore {
    pub(crate) fn new(database: LazyDatabase) -> Self {
        Self { database }
    }

    pub async fn read(&self) -> Result<AutoStudy, AutoStudyError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(AutoStudyError::Database)?
        else {
            return Ok(AutoStudy::Ask);
        };
        let rows = AutoStudyRow::filter_by_scope(PROJECT_SCOPE.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<AutoStudyError>(
                self.database.path(),
                t!(AUTO_STUDY_READ),
            ))?;
        Ok(rows
            .into_iter()
            .next()
            .map(|row| row.choice.into())
            .unwrap_or(AutoStudy::Ask))
    }

    pub async fn record(
        &self,
        choice: AutoStudy,
        now: TimestampMs,
    ) -> Result<(), AutoStudyError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(AutoStudyError::Database)?;
        let mut tx = db.transaction().await.map_err(failure::<AutoStudyError>(
            self.database.path(),
            t!(AUTO_STUDY_RECORD),
        ))?;
        AutoStudyRow::filter_by_scope(PROJECT_SCOPE.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<AutoStudyError>(
                self.database.path(),
                t!(AUTO_STUDY_RECORD),
            ))?;
        toasty::create!(AutoStudyRow {
            scope: PROJECT_SCOPE.to_owned(),
            choice: AutoStudyChoiceRow::from(choice),
            updated_at_ms: now,
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<AutoStudyError>(
            self.database.path(),
            t!(AUTO_STUDY_RECORD),
        ))?;
        tx.commit().await.map_err(failure::<AutoStudyError>(
            self.database.path(),
            t!(AUTO_STUDY_RECORD),
        ))?;
        Ok(())
    }
}
