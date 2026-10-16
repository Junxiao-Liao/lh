use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

use super::StoreError;

macro_rules! integer_type {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(pub i64);

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                i64::column_result(value).map(Self)
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                self.0.to_sql()
            }
        }
    )+};
}

integer_type!(EntryOrdinal, AdmissionSeq, EpochSeq, TimestampMs, ByteCount);

macro_rules! record_id {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, StoreError> {
                let value = value.into();
                if value.is_empty() || value.len() > 128
                    || !value.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                {
                    return Err(StoreError::InvalidId(value));
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str { &self.0 }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                Self::new(value.as_str()?).map_err(|error| FromSqlError::Other(Box::new(error)))
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> { self.0.to_sql() }
        }
    )+};
}

record_id!(SessionId, ArtifactId);

macro_rules! stored_enum {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(ToSqlOutput::from(match self { $(Self::$variant => $value),+ }))
            }
        }
    };
}

stored_enum!(EntryKind {
    UserMessage => "user_message",
    AssistantMessage => "assistant_message",
    ToolCall => "tool_call",
    ToolResult => "tool_result",
    TurnBoundary => "turn_boundary",
    CompactionSummary => "compaction_summary",
});

stored_enum!(EpochReason { Creation => "creation", Reduction => "reduction" });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMetadata {
    pub id: SessionId,
    pub title: Option<String>,
    pub active_leaf: Option<EntryOrdinal>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEntry {
    pub ordinal: EntryOrdinal,
    pub parent: Option<EntryOrdinal>,
    pub kind: EntryKind,
    pub payload: String,
    pub created_at: TimestampMs,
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
pub struct ContextEpoch {
    pub sequence: EpochSeq,
    pub start_entry: EntryOrdinal,
    pub reason: EpochReason,
    pub started_at: TimestampMs,
    pub completed_at: Option<TimestampMs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactRecord {
    pub id: ArtifactId,
    pub path: String,
    pub byte_count: ByteCount,
    pub created_at: TimestampMs,
}
