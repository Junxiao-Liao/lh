pub(super) const INVALID_TITLE: &str = "session.invalid_title";
pub(super) const COPIED_TITLE: &str = "session.copied_title";
pub(super) const UNEXPECTED_SCHEMA: &str = "session.unexpected_schema";
pub(super) const SESSION_MISMATCH: &str = "session.session_mismatch";

pub(super) const OPERATION_INITIALIZE: &str = "session.operation.initialize";
pub(super) const OPERATION_READ_METADATA: &str = "session.operation.read_metadata";
pub(super) const OPERATION_SET_TITLE: &str = "session.operation.set_title";
pub(super) const OPERATION_SET_MODEL: &str = "session.operation.set_model";
pub(super) const OPERATION_SET_PARENT: &str = "session.operation.set_parent";
pub(super) const OPERATION_RECORD_USAGE: &str = "session.operation.record_usage";
pub(super) const OPERATION_READ_USAGE: &str = "session.operation.read_usage";

pub(crate) const DELEGATION_UNAVAILABLE: &str = "session.delegation_unavailable";
pub(crate) const INVALID_MODEL_REFERENCE: &str = "session.invalid_model_reference";
pub(crate) const CHILD_OPEN_ELSEWHERE: &str = "session.child_open_elsewhere";
pub(crate) const UNKNOWN_AGENT: &str = "session.unknown_agent";
pub(crate) const CHILD_COMPLETION_LOST: &str = "session.child_completion_lost";
pub(crate) const CHILD_TASK_PANICKED: &str = "session.child_task_panicked";
pub(crate) const CHILD_CANCELLED: &str = "session.child_cancelled";
pub(crate) const CHILD_INTERRUPTED_ON_REOPEN: &str = "session.child_interrupted_on_reopen";
pub(crate) const CHILD_REPORT_FAILED: &str = "session.child_report_failed";
pub(crate) const FULL_REPORT_LINE: &str = "session.full_report_line";
pub(crate) const CHILD_NOTIFICATION: &str = "session.child_notification";
pub(crate) const CHILD_FAILURE_NOTIFICATION: &str = "session.child_failure_notification";
pub(crate) const CHILD_INTERRUPTED_RECONCILE_NOTIFICATION: &str =
    "session.child_interrupted_reconcile_notification";
