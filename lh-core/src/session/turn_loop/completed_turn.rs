use crate::session::entry_tree::MessageEntry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletedTurn {
    pub user_entries: Vec<MessageEntry>,
    pub assistant_entry: MessageEntry,
    pub boundary_entry: MessageEntry,
}
