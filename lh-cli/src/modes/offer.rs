//! The study offer: a three-option selection shown when entering auto in an
//! unstudied project. Selection only, no typed answer.

use ratatui::{style::Style, text::Line};
use rust_i18n::t;

use crate::{selection::Selection, theme::Theme};

use super::strings::{OFFER_LEARN, OFFER_NEVER, OFFER_NOT_NOW, OFFER_TITLE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyChoice {
    Learn,
    NotNow,
    Never,
}

pub struct StudyOffer {
    pub session: String,
    pub selection: Selection,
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

pub fn render(offer: &StudyOffer, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::styled(
        t!(OFFER_TITLE).to_string(),
        Style::default().fg(theme.text_strong),
    )];
    lines.extend(crate::render::selection_lines(&offer.selection, theme));
    lines
}