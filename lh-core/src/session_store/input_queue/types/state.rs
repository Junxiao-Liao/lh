use crate::session_store::{EntryOrdinal, TimestampMs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputState {
    Admitted,
    Delivered {
        entry: EntryOrdinal,
        at: TimestampMs,
    },
}
