use lh_core::{ApprovalMode, AutoStudy};
use rust_i18n::t;

use super::strings::STUDY_PROMPT;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StudyPhase {
    #[default]
    Idle,
    Checking {
        session: String,
    },
    Offering {
        session: String,
    },
    Learning {
        session: String,
    },
}

pub fn study_required(target: ApprovalMode, present: bool, auto_study: AutoStudy) -> bool {
    target == ApprovalMode::Auto && !present && auto_study != AutoStudy::Never
}

pub fn prompt() -> String {
    t!(STUDY_PROMPT).to_string()
}
