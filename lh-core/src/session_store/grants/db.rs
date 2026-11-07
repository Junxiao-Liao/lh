use super::super::{
    TimestampMs,
    schema::{GrantKindRow, ProjectGrantRow, SessionGrantRow},
};
use super::types::{GrantColumns, GrantId, GrantKind, GrantRow};

pub(crate) mod session {
    use super::*;

    pub(crate) async fn insert(
        db: &mut toasty::Db,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> toasty::Result<GrantRow> {
        let mut tx = db.transaction().await?;
        let existing = SessionGrantRow::all().exec(&mut tx).await?;
        let mut matched = None;
        for row in existing {
            let grant: GrantRow = row.into();
            if grant.columns == *columns {
                matched = Some(grant);
                break;
            }
        }
        let grant = match matched {
            Some(grant) => grant,
            None => {
                let row = toasty::create!(SessionGrantRow {
                    kind: GrantKindRow::from(columns.kind),
                    program: columns.program.clone(),
                    argument_prefix: columns.argument_prefix.clone(),
                    path_scope: columns.path_scope.clone(),
                    host: columns.host.clone(),
                    created_at_ms: now,
                })
                .exec(&mut tx)
                .await?;
                row.into()
            }
        };
        tx.commit().await?;
        Ok(grant)
    }

    pub(crate) async fn list(db: &mut toasty::Db) -> toasty::Result<Vec<GrantRow>> {
        let rows = SessionGrantRow::all()
            .order_by(SessionGrantRow::fields().grant_id().asc())
            .exec(db)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn revoke(db: &mut toasty::Db, id: GrantId) -> toasty::Result<()> {
        SessionGrantRow::filter_by_grant_id(id.0)
            .delete()
            .exec(db)
            .await?;
        Ok(())
    }

    impl From<SessionGrantRow> for GrantRow {
        fn from(row: SessionGrantRow) -> Self {
            Self {
                id: GrantId(row.grant_id),
                columns: GrantColumns {
                    kind: row.kind.into(),
                    program: row.program,
                    argument_prefix: row.argument_prefix,
                    path_scope: row.path_scope,
                    host: row.host,
                },
                created_at: row.created_at_ms,
            }
        }
    }
}

pub(crate) mod project {
    use super::*;

    pub(crate) async fn insert(
        db: &mut toasty::Db,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> toasty::Result<GrantRow> {
        let mut tx = db.transaction().await?;
        let existing = ProjectGrantRow::all().exec(&mut tx).await?;
        let mut matched = None;
        for row in existing {
            let grant: GrantRow = row.into();
            if grant.columns == *columns {
                matched = Some(grant);
                break;
            }
        }
        let grant = match matched {
            Some(grant) => grant,
            None => {
                let row = toasty::create!(ProjectGrantRow {
                    kind: GrantKindRow::from(columns.kind),
                    program: columns.program.clone(),
                    argument_prefix: columns.argument_prefix.clone(),
                    path_scope: columns.path_scope.clone(),
                    host: columns.host.clone(),
                    created_at_ms: now,
                })
                .exec(&mut tx)
                .await?;
                row.into()
            }
        };
        tx.commit().await?;
        Ok(grant)
    }

    pub(crate) async fn list(db: &mut toasty::Db) -> toasty::Result<Vec<GrantRow>> {
        let rows = ProjectGrantRow::all()
            .order_by(ProjectGrantRow::fields().grant_id().asc())
            .exec(db)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn revoke(db: &mut toasty::Db, id: GrantId) -> toasty::Result<()> {
        ProjectGrantRow::filter_by_grant_id(id.0)
            .delete()
            .exec(db)
            .await?;
        Ok(())
    }

    impl From<ProjectGrantRow> for GrantRow {
        fn from(row: ProjectGrantRow) -> Self {
            Self {
                id: GrantId(row.grant_id),
                columns: GrantColumns {
                    kind: row.kind.into(),
                    program: row.program,
                    argument_prefix: row.argument_prefix,
                    path_scope: row.path_scope,
                    host: row.host,
                },
                created_at: row.created_at_ms,
            }
        }
    }
}

impl From<GrantKind> for GrantKindRow {
    fn from(kind: GrantKind) -> Self {
        match kind {
            GrantKind::Command => Self::Command,
            GrantKind::Path => Self::PathScope,
            GrantKind::Egress => Self::Egress,
        }
    }
}

impl From<GrantKindRow> for GrantKind {
    fn from(kind: GrantKindRow) -> Self {
        match kind {
            GrantKindRow::Command => Self::Command,
            GrantKindRow::PathScope => Self::Path,
            GrantKindRow::Egress => Self::Egress,
        }
    }
}
