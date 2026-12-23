use rust_i18n::t;

use crate::{
    extensions::strings::{
        INSTALL_OPERATION_LIST, INSTALL_OPERATION_RECORD, INSTALL_OPERATION_REMOVE,
    },
    store::{LazyDatabase, begin_write_tx, failure},
};

use super::{
    orm::{ExtensionInstallRow, InstallSourceKindRow},
    types::{InstallError, InstallRecord, InstallScope},
};

#[derive(Clone)]
pub struct InstallStore {
    database: LazyDatabase,
    scope: InstallScope,
}

impl InstallStore {
    pub(crate) fn new(database: LazyDatabase, scope: InstallScope) -> Self {
        Self { database, scope }
    }

    pub fn scope(&self) -> InstallScope {
        self.scope
    }

    pub async fn list(&self) -> Result<Vec<InstallRecord>, InstallError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(InstallError::Database)?
        else {
            return Ok(Vec::new());
        };
        let rows = ExtensionInstallRow::all()
            .order_by(ExtensionInstallRow::fields().extension_name().asc())
            .exec(&mut *db)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_LIST),
            ))?;
        Ok(rows
            .into_iter()
            .map(|row| row_to_record(row, self.scope))
            .collect())
    }

    pub async fn record(&self, record: &InstallRecord) -> Result<(), InstallError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(InstallError::Database)?;
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_RECORD),
            ))?;
        ExtensionInstallRow::filter_by_extension_name(record.extension_name.clone())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_RECORD),
            ))?;
        toasty::create!(ExtensionInstallRow {
            extension_name: record.extension_name.clone(),
            source_kind: InstallSourceKindRow::from(record.source_kind),
            source_spec: record.source_spec.clone(),
            git_repo: record.git_repo.clone(),
            git_ref: record.git_ref.clone(),
            git_commit: record.git_commit.clone(),
            installed_at_ms: record.installed_at_ms,
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<InstallError>(
            self.database.path(),
            t!(INSTALL_OPERATION_RECORD),
        ))?;
        tx.commit().await.map_err(failure::<InstallError>(
            self.database.path(),
            t!(INSTALL_OPERATION_RECORD),
        ))?;
        Ok(())
    }

    pub async fn find_by_name_or_source(
        &self,
        target: &str,
    ) -> Result<Option<InstallRecord>, InstallError> {
        let trimmed = target.trim();
        let records = self.list().await?;
        Ok(records.into_iter().find(|record| {
            record.extension_name == trimmed
                || record.source_spec == trimmed
                || record.git_repo.as_deref() == Some(trimmed)
        }))
    }

    pub async fn remove(&self, extension_name: &str) -> Result<bool, InstallError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(InstallError::Database)?
        else {
            return Ok(false);
        };
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_REMOVE),
            ))?;
        let existing = ExtensionInstallRow::filter_by_extension_name(extension_name.to_owned())
            .exec(&mut tx)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_REMOVE),
            ))?;
        if existing.is_empty() {
            return Ok(false);
        }
        ExtensionInstallRow::filter_by_extension_name(extension_name.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<InstallError>(
                self.database.path(),
                t!(INSTALL_OPERATION_REMOVE),
            ))?;
        tx.commit().await.map_err(failure::<InstallError>(
            self.database.path(),
            t!(INSTALL_OPERATION_REMOVE),
        ))?;
        Ok(true)
    }
}

fn row_to_record(row: ExtensionInstallRow, scope: InstallScope) -> InstallRecord {
    InstallRecord {
        extension_name: row.extension_name,
        scope,
        source_kind: row.source_kind.into(),
        source_spec: row.source_spec,
        git_repo: row.git_repo,
        git_ref: row.git_ref,
        git_commit: row.git_commit,
        installed_at_ms: row.installed_at_ms,
    }
}
