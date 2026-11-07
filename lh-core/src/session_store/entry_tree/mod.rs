mod db;
mod types;

pub(super) use db::{append, exists, page, read};
pub use types::{EntryKind, EntryOrdinal, MessageEntry};
