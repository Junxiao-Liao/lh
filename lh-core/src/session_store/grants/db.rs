use rusqlite::{Connection, Row, params, types::Type};

use super::super::TimestampMs;
use super::types::{GrantColumns, GrantId, GrantKind, GrantRow};

pub(crate) fn insert(
    connection: &Connection,
    columns: &GrantColumns,
    now: TimestampMs,
) -> rusqlite::Result<GrantRow> {
    connection.execute(
        "INSERT OR IGNORE INTO session_grant
             (kind, program, argument_prefix, path_scope, host, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            columns.kind.as_str(),
            columns.program,
            columns.argument_prefix,
            columns.path_scope,
            columns.host,
            now
        ],
    )?;
    connection.query_row(
        "SELECT grant_id, kind, program, argument_prefix, path_scope, host, created_at_ms
         FROM session_grant
         WHERE kind = ?1
           AND IFNULL(program, '') = IFNULL(?2, '')
           AND IFNULL(argument_prefix, '') = IFNULL(?3, '')
           AND IFNULL(path_scope, '') = IFNULL(?4, '')
           AND IFNULL(host, '') = IFNULL(?5, '')",
        params![
            columns.kind.as_str(),
            columns.program,
            columns.argument_prefix,
            columns.path_scope,
            columns.host
        ],
        grant_row,
    )
}

pub(crate) fn list(connection: &Connection) -> rusqlite::Result<Vec<GrantRow>> {
    let mut statement = connection.prepare(
        "SELECT grant_id, kind, program, argument_prefix, path_scope, host, created_at_ms
         FROM session_grant ORDER BY grant_id",
    )?;
    statement.query_map([], grant_row)?.collect()
}

pub(crate) fn revoke(connection: &Connection, id: GrantId) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM session_grant WHERE grant_id = ?1", [id])?;
    Ok(())
}

fn grant_row(row: &Row<'_>) -> rusqlite::Result<GrantRow> {
    let kind: String = row.get(1)?;
    let kind = GrantKind::parse(&kind)
        .ok_or_else(|| rusqlite::Error::InvalidColumnType(1, "kind".into(), Type::Text))?;
    Ok(GrantRow {
        id: row.get(0)?,
        columns: GrantColumns {
            kind,
            program: row.get(2)?,
            argument_prefix: row.get(3)?,
            path_scope: row.get(4)?,
            host: row.get(5)?,
        },
        created_at: row.get(6)?,
    })
}
