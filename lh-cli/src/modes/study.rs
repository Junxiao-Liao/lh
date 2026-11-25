use lh_core::{ApprovalMode, AutoStudy};
use rust_i18n::t;

use super::strings::STUDY_PROMPT;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StudyPhase {
    #[default]
    Idle,
    Checking { session: String },
    Offering { session: String },
    Learning { session: String },
}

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