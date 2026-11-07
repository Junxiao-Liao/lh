use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};

use super::super::TimestampMs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrantId(pub i64);

impl FromSql for GrantId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

impl ToSql for GrantId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantKind {
    Command,
    Path,
    Egress,
}

impl GrantKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Path => "path",
            Self::Egress => "egress",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "command" => Some(Self::Command),
            "path" => Some(Self::Path),
            "egress" => Some(Self::Egress),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantColumns {
    pub kind: GrantKind,
    pub program: Option<String>,
    pub argument_prefix: Option<String>,
    pub path_scope: Option<String>,
    pub host: Option<String>,
}

impl GrantColumns {
    pub fn command(
        program: impl Into<String>,
        argument_prefix: impl Into<String>,
        path_scope: impl Into<String>,
    ) -> Self {
        Self {
            kind: GrantKind::Command,
            program: Some(program.into()),
            argument_prefix: Some(argument_prefix.into()),
            path_scope: Some(path_scope.into()),
            host: None,
        }
    }

    pub fn path(path_scope: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::Path,
            program: None,
            argument_prefix: None,
            path_scope: Some(path_scope.into()),
            host: None,
        }
    }

    pub fn egress(host: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::Egress,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: Some(host.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantRow {
    pub id: GrantId,
    pub columns: GrantColumns,
    pub created_at: TimestampMs,
}
