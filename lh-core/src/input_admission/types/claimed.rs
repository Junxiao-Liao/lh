use crate::entry_tree::MessageEntry;

use super::input::DurableInput;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClaimedInput {
    pub input: DurableInput,
    pub entry: MessageEntry,
}
