use serde::{Deserialize, Serialize};

use crate::store::SessionId;

use super::task::TaskState;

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