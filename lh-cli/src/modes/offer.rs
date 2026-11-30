use rust_i18n::t;

use crate::selection::Selection;

use super::strings::{OFFER_LEARN, OFFER_NEVER, OFFER_NOT_NOW};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyChoice {
    Learn,
    NotNow,
    Never,
}

pub struct StudyOffer {
    pub session: String,
    pub selection: Selection,
    pub scroll: usize,
}

impl StudyOffer {
    pub fn new(session: String) -> Self {
        Self {
            session,
            selection: Selection::new(vec![
                t!(OFFER_LEARN).to_string(),
                t!(OFFER_NOT_NOW).to_string(),
                t!(OFFER_NEVER).to_string(),
            ]),
            scroll: 0,
        }
    }

    pub fn choice(&self) -> StudyChoice {
        match self.selection.selected_index() {
            Some(1) => StudyChoice::NotNow,
            Some(2) => StudyChoice::Never,
            _ => StudyChoice::Learn,
        }
    }
}
