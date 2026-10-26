use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

use super::super::{EntryOrdinal, TimestampMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContextSeq(pub i64);

impl FromSql for ContextSeq {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

impl ToSql for ContextSeq {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextReason {
    Creation,
    Compaction,
}

impl FromSql for ContextReason {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "creation" => Ok(Self::Creation),
            "compaction" => Ok(Self::Compaction),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

impl ToSql for ContextReason {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(match self {
            Self::Creation => "creation",
            Self::Compaction => "compaction",
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveContext {
    pub sequence: ContextSeq,
    pub start_entry: EntryOrdinal,
    pub reason: ContextReason,
    pub started_at: TimestampMs,
    pub completed_at: Option<TimestampMs>,
}
