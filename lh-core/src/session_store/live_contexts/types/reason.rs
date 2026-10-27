use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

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
