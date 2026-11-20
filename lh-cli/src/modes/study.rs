//! The study-pass state: when entering auto needs the guided pass, and the
//! visible prompt that starts it. Completion is a turn end with memory
//! entries; canceling restores the previous mode because nothing is written
//! until activation.

use lh_core::{ApprovalMode, AutoStudy};
use rust_i18n::t;

use super::strings::STUDY_PROMPT;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StudyPhase {
    #[default]
    Idle,
    /// A mode switch waits for the memory-presence read.
    Checking { session: String },
    /// The learn / not-now / never offer is open.
    Offering { session: String },
    /// The guided pass runs as ordinary turns in this session.
    Learning { session: String },
}

/// Whether switching to the target mode must offer the study pass first.
pub fn study_required(target: ApprovalMode, present: bool, auto_study: AutoStudy) -> bool {
    target == ApprovalMode::Auto && !present && auto_study != AutoStudy::Never
}

pub fn prompt() -> String {
    t!(STUDY_PROMPT).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unstudied_auto_entry_offers_the_pass() {
        assert!(study_required(ApprovalMode::Auto, false, AutoStudy::Ask));
        assert!(!study_required(ApprovalMode::Auto, true, AutoStudy::Ask));
        assert!(!study_required(ApprovalMode::Auto, false, AutoStudy::Never));
        assert!(!study_required(ApprovalMode::Manual, false, AutoStudy::Ask));
        assert!(!study_required(ApprovalMode::MoreAuto, false, AutoStudy::Ask));
    }
}