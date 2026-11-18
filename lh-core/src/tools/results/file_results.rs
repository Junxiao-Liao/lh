use serde::{Deserialize, Serialize};

/// What a read served: the resource revision and the exact line range, so a
/// later edit or citation can name the same content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServedFile {
    pub path: String,
    pub revision: String,
    pub first_line: u64,
    pub last_line: u64,
    pub total_lines: u64,
}

/// One file's write outcome in an edit or write call: the resulting revision
/// and whether the write committed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWrite {
    pub path: String,
    pub revision: String,
    pub committed: bool,
}

/// The served image's identity; its bytes live in the paired output file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRecord {
    pub mime: String,
    pub width: u32,
    pub height: u32,
}
