use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

use super::super::TimestampMs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntryOrdinal(pub i64);

impl FromSql for EntryOrdinal {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

impl ToSql for EntryOrdinal {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    UserMessage,
    AssistantMessage,
    ToolCall,
    ToolResult,
    TurnBoundary,
    CompactionSummary,
}

impl FromSql for EntryKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "user_message" => Ok(Self::UserMessage),
            "assistant_message" => Ok(Self::AssistantMessage),
            "tool_call" => Ok(Self::ToolCall),
            "tool_result" => Ok(Self::ToolResult),
            "turn_boundary" => Ok(Self::TurnBoundary),
            "compaction_summary" => Ok(Self::CompactionSummary),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

impl ToSql for EntryKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(match self {
            Self::UserMessage => "user_message",
            Self::AssistantMessage => "assistant_message",
            Self::ToolCall => "tool_call",
            Self::ToolResult => "tool_result",
            Self::TurnBoundary => "turn_boundary",
            Self::CompactionSummary => "compaction_summary",
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEntry {
    pub ordinal: EntryOrdinal,
    pub parent: Option<EntryOrdinal>,
    pub kind: EntryKind,
    pub payload: String,
    pub created_at: TimestampMs,
}
