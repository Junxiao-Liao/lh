use crate::session::entry_tree::MessageEntry;

use super::input::DurableInput;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimedInput {
    pub input: DurableInput,
    pub entry: MessageEntry,
}
