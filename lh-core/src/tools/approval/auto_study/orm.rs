use toasty::Model;
use toasty::schema::Model as _;

use super::types::AutoStudy;
use crate::store::TimestampMs;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum AutoStudyChoiceRow {
    #[column(variant = "ask")]
    Ask,
    #[column(variant = "never")]
    Never,
}

impl From<AutoStudy> for AutoStudyChoiceRow {
    fn from(choice: AutoStudy) -> Self {
        match choice {
            AutoStudy::Ask => Self::Ask,
            AutoStudy::Never => Self::Never,
        }
    }
}

impl From<AutoStudyChoiceRow> for AutoStudy {
    fn from(row: AutoStudyChoiceRow) -> Self {
        match row {
            AutoStudyChoiceRow::Ask => Self::Ask,
            AutoStudyChoiceRow::Never => Self::Never,
        }
    }
}

#[derive(Debug, Model)]
#[table = "auto_study_state"]
pub(super) struct AutoStudyRow {
    #[key]
    pub(super) scope: String,
    pub(super) choice: AutoStudyChoiceRow,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    AutoStudyRow::register(set);
}
