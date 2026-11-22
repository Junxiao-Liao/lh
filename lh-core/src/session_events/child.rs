//! The child-session vocabulary: how a delegation runs and the live summary
//! the frontend renders. Plain data below the capability features; the child
//! registry and the subagent tool mirror these values. Run states reuse
//! `TaskState`: a child run and a background task share one lifecycle.

use serde::{Deserialize, Serialize};

use crate::store::SessionId;

use super::task::TaskState;

/// How a child run was started. A foreground run the user detaches becomes a
/// `Background` run without restarting the child.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChildDisposition {
    Foreground,
    Background,
}

impl ChildDisposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Foreground => "foreground",
            Self::Background => "background",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "foreground" => Some(Self::Foreground),
            "background" => Some(Self::Background),
            _ => None,
        }
    }
}

/// What a child may do: the read-only built-in or the write-capable one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChildAccess {
    #[serde(rename = "read-only")]
    ReadOnly,
    #[serde(rename = "write")]
    Write,
}

impl ChildAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Write => "write",
        }
    }
}

/// The live footer view of one child run: enough to label and select it
/// without opening the child session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildSummary {
    pub child_id: SessionId,
    pub agent: String,
    pub label: String,
    pub disposition: ChildDisposition,
    pub state: TaskState,
    pub model: String,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn stored_values_are_protocol_words() {
        assert_eq!(
            serde_json::to_string(&ChildDisposition::Foreground).unwrap(),
            "\"foreground\""
        );
        assert_eq!(ChildDisposition::parse("background"), Some(ChildDisposition::Background));
        assert_eq!(ChildDisposition::parse("monitor"), None);
    }
}