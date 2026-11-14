use crate::store::TimestampMs;

use super::orm::GrantKindRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrantId(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantKind {
    Command,
    Path,
    PathWrite,
    Egress,
}

impl GrantKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Path => "path",
            Self::PathWrite => "path-write",
            Self::Egress => "egress",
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

    pub fn path_write(path_scope: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::PathWrite,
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

impl From<GrantKind> for GrantKindRow {
    fn from(kind: GrantKind) -> Self {
        match kind {
            GrantKind::Command => Self::Command,
            GrantKind::Path => Self::PathScope,
            GrantKind::PathWrite => Self::PathWrite,
            GrantKind::Egress => Self::Egress,
        }
    }
}

impl From<GrantKindRow> for GrantKind {
    fn from(kind: GrantKindRow) -> Self {
        match kind {
            GrantKindRow::Command => Self::Command,
            GrantKindRow::PathScope => Self::Path,
            GrantKindRow::PathWrite => Self::PathWrite,
            GrantKindRow::Egress => Self::Egress,
        }
    }
}
