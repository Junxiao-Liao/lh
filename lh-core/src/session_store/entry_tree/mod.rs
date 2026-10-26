mod db;
mod types;

pub(super) use db::{append, page, read};
pub use types::{EntryKind, EntryOrdinal, MessageEntry};
