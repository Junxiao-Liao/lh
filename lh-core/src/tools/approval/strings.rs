pub(super) const REVIEW_UNAVAILABLE: &str = "approval.review_unavailable";
pub(super) const ANSWER_UNAVAILABLE: &str = "approval.answer_unavailable";
pub(super) const REJECTED_WITH_REASON: &str = "approval.rejected_with_reason";
pub(super) const GRANT_UNAVAILABLE: &str = "approval.grant_unavailable";
pub(super) const GRANT_STORE_UNAVAILABLE: &str = "approval.grant_store_unavailable";
pub(super) const AUDIT_UNAVAILABLE: &str = "approval.audit_unavailable";
pub(super) const YOLO_AUDIT_LOST: &str = "approval.yolo_audit_lost";
pub(super) const UNKNOWN_ENTRY: &str = "approval.unknown_entry";
pub(super) const INVALID_MODE: &str = "approval.invalid_mode";
pub(super) const AUTO_STUDY_READ: &str = "approval.auto_study.operation.read";
pub(super) const AUTO_STUDY_RECORD: &str = "approval.auto_study.operation.record";
pub(super) const REVIEWER_BROKEN: &str = "approval.reviewer_broken";
pub(super) const REVIEWER_CONTEXT: &str = "approval.reviewer_context";
pub(super) const REVIEWER_INSTRUCTION: &str = "approval.reviewer_instruction";
pub(super) const INVALID_REVIEWER_MODEL: &str = "approval.invalid_reviewer_model";
pub(super) const INVALID_REVIEWER_EFFORT: &str = "approval.invalid_reviewer_effort";

pub(super) const OPERATION_LIST_GRANTS: &str = "approval.operation.list_grants";
pub(super) const OPERATION_RECORD_GRANT: &str = "approval.operation.record_grant";
pub(super) const OPERATION_REVOKE_GRANT: &str = "approval.operation.revoke_grant";
pub(super) const OPERATION_RECORD_APPROVAL_DECISION: &str =
    "approval.operation.record_approval_decision";
pub(super) const OPERATION_LIST_APPROVAL_DECISIONS: &str =
    "approval.operation.list_approval_decisions";

pub(super) const PROJECT_OPERATION_LIST_GRANTS: &str =
    "approval.project_grant.operation.list_grants";
pub(super) const PROJECT_OPERATION_RECORD_GRANT: &str =
    "approval.project_grant.operation.record_grant";
pub(super) const PROJECT_OPERATION_REVOKE_GRANT: &str =
    "approval.project_grant.operation.revoke_grant";

pub(super) const CHILD_POLICY_COMMAND: &str = "approval.child_policy_command";
pub(super) const CHILD_POLICY_WRITE: &str = "approval.child_policy_write";
pub(super) const CHILD_POLICY_MEMORY: &str = "approval.child_policy_memory";
pub(super) const CHILD_POLICY_DELEGATION: &str = "approval.child_policy_delegation";
