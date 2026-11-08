use crate::{session::entry_tree::EntryOrdinal, store::TimestampMs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputState {
    Admitted,
    Delivered {
        entry: EntryOrdinal,
        at: TimestampMs,
    },
}
