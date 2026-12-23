mod commit;
mod edit_arguments;
mod edit_result;
mod edit_tool;
mod exact;
pub(crate) mod hashline;
mod lazy;
mod lazy_prompt;
mod mode;
mod patch;
mod prepare;
mod schema;
mod search_replace;
mod strings;

pub(crate) use edit_result::{CommittedEditResult, committed, failed, rejected};
pub(crate) use edit_tool::{EditTool, EditToolSpec};
pub use lazy::{ApplyEffortKey, ApplyModelKey};
pub use mode::{EditMode, EditModeKey};

use crate::configuration::KeyEntry;

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    let mut keys = mode::config_keys();
    keys.extend(lazy::config_keys());
    keys
}
