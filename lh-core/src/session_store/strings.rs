pub(super) const INVALID_ID: &str = "session_store.invalid_id";
pub(super) const INVALID_OUTPUT_PATH: &str = "session_store.invalid_output_path";
pub(super) const INVALID_TITLE: &str = "session_store.invalid_title";
pub(super) const INPUT_NOT_PENDING: &str = "session_store.input_not_pending";
pub(super) const CONTEXT_NOT_OPEN: &str = "session_store.context_not_open";
pub(super) const UNEXPECTED_SCHEMA: &str = "session_store.unexpected_schema";
pub(super) const SESSION_MISMATCH: &str = "session_store.session_mismatch";
pub(super) const DATABASE: &str = "session_store.database";

pub(super) const OPERATION_OPEN: &str = "session_store.operation.open";
pub(super) const OPERATION_CONFIGURE_CONNECTION: &str =
    "session_store.operation.configure_connection";
pub(super) const OPERATION_INITIALIZE: &str = "session_store.operation.initialize";
pub(super) const OPERATION_CONFIGURE_JOURNAL: &str = "session_store.operation.configure_journal";
pub(super) const OPERATION_READ_METADATA: &str = "session_store.operation.read_metadata";
pub(super) const OPERATION_SET_TITLE: &str = "session_store.operation.set_title";
pub(super) const OPERATION_SET_ACTIVE_LEAF: &str = "session_store.operation.set_active_leaf";
pub(super) const OPERATION_APPEND_ENTRY: &str = "session_store.operation.append_entry";
pub(super) const OPERATION_READ_ENTRY: &str = "session_store.operation.read_entry";
pub(super) const OPERATION_PAGE_ENTRIES: &str = "session_store.operation.page_entries";
pub(super) const OPERATION_ADMIT_INPUT: &str = "session_store.operation.admit_input";
pub(super) const OPERATION_DELIVER_INPUT: &str = "session_store.operation.deliver_input";
pub(super) const OPERATION_READ_INPUT: &str = "session_store.operation.read_input";
pub(super) const OPERATION_PAGE_PENDING_INPUTS: &str =
    "session_store.operation.page_pending_inputs";
pub(super) const OPERATION_CLAIM_PENDING_INPUTS: &str =
    "session_store.operation.claim_pending_inputs";
pub(super) const OPERATION_START_LIVE_CONTEXT: &str = "session_store.operation.start_live_context";
pub(super) const OPERATION_COMPLETE_LIVE_CONTEXT: &str =
    "session_store.operation.complete_live_context";
pub(super) const OPERATION_READ_LIVE_CONTEXT: &str = "session_store.operation.read_live_context";
pub(super) const OPERATION_READ_OPEN_LIVE_CONTEXT: &str =
    "session_store.operation.read_open_live_context";
pub(super) const OPERATION_RECORD_OUTPUT_FILE: &str = "session_store.operation.record_output_file";
pub(super) const OPERATION_READ_OUTPUT_FILE: &str = "session_store.operation.read_output_file";

#[cfg(test)]
pub(super) const ALL: &[&str] = &[
    INVALID_ID,
    INVALID_OUTPUT_PATH,
    INVALID_TITLE,
    INPUT_NOT_PENDING,
    CONTEXT_NOT_OPEN,
    UNEXPECTED_SCHEMA,
    SESSION_MISMATCH,
    DATABASE,
    OPERATION_OPEN,
    OPERATION_CONFIGURE_CONNECTION,
    OPERATION_INITIALIZE,
    OPERATION_CONFIGURE_JOURNAL,
    OPERATION_READ_METADATA,
    OPERATION_SET_TITLE,
    OPERATION_SET_ACTIVE_LEAF,
    OPERATION_APPEND_ENTRY,
    OPERATION_READ_ENTRY,
    OPERATION_PAGE_ENTRIES,
    OPERATION_ADMIT_INPUT,
    OPERATION_DELIVER_INPUT,
    OPERATION_READ_INPUT,
    OPERATION_PAGE_PENDING_INPUTS,
    OPERATION_CLAIM_PENDING_INPUTS,
    OPERATION_START_LIVE_CONTEXT,
    OPERATION_COMPLETE_LIVE_CONTEXT,
    OPERATION_READ_LIVE_CONTEXT,
    OPERATION_READ_OPEN_LIVE_CONTEXT,
    OPERATION_RECORD_OUTPUT_FILE,
    OPERATION_READ_OUTPUT_FILE,
];

#[cfg(test)]
mod tests {
    use super::*;
    use rust_i18n::t;

    #[test]
    fn every_key_resolves() {
        for &key in ALL {
            assert_ne!(&*t!(key), key, "catalog has no entry for {key}");
        }
    }
}
