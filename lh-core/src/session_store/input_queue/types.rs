use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

use super::super::{EntryOrdinal, MessageEntry, TimestampMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AdmissionSeq(pub i64);

impl FromSql for AdmissionSeq {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

impl ToSql for AdmissionSeq {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputState {
    Admitted,
    Delivered {
        entry: EntryOrdinal,
        at: TimestampMs,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurableInput {
    pub sequence: AdmissionSeq,
    pub payload: String,
    pub admitted_at: TimestampMs,
    pub state: InputState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimedInput {
    pub input: DurableInput,
    pub entry: MessageEntry,
}
