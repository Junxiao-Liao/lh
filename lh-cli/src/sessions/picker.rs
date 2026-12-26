use lh_core::api::session::{SessionListing, SessionProblem};

use crate::search_list::SearchList;
use crate::ui::StatusBannerTone;

pub struct SessionPicker {
    pub listings: Vec<SessionListing>,
    pub notice: Option<(String, StatusBannerTone)>,
    pub list: SearchList,
}

impl SessionPicker {
    pub fn new(listings: Vec<SessionListing>) -> Self {
        let labels = listings.iter().map(picker_label).collect();
        Self {
            listings,
            notice: None,
            list: SearchList::new(labels),
        }
    }

    pub fn selected(&self) -> Option<&SessionListing> {
        self.list
            .selection
            .selected_index()
            .and_then(|index| self.listings.get(index))
    }
}

pub fn title_line(text: &str) -> String {
    crate::ui::on_one_line(&crate::skills::display_text(text))
}

pub(super) fn picker_label(listing: &SessionListing) -> String {
    [
        Some(listing_name(listing)),
        Some(listing.id.as_str().to_owned()),
        text_beside_name(listing),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("  ")
}

pub(crate) fn unreadable_title(problem: SessionProblem) -> String {
    let reason = rust_i18n::t!(match problem {
        SessionProblem::MadeByNewerVersion => super::strings::MADE_BY_NEWER_VERSION,
        SessionProblem::Busy => super::strings::BUSY,
        SessionProblem::Damaged => super::strings::DAMAGED,
    });
    rust_i18n::t!(super::strings::CANNOT_BE_READ, reason = reason).to_string()
}

pub(super) fn listing_name(listing: &SessionListing) -> String {
    if let Some(problem) = listing.problem {
        return unreadable_title(problem);
    }
    let first_message = first_line(listing);
    match listing.title.as_deref().map(title_line) {
        Some(title) if !title.trim().is_empty() => first_message
            .filter(|message| message.starts_with(title.trim_end_matches('…')))
            .unwrap_or(title),
        _ => rust_i18n::t!(super::strings::UNTITLED).to_string(),
    }
}

pub(super) fn text_beside_name(listing: &SessionListing) -> Option<String> {
    let name = listing_name(listing);
    first_line(listing).filter(|message| !name.contains(message))
}

fn first_line(listing: &SessionListing) -> Option<String> {
    let text = crate::skills::display_text(listing.first_message.as_deref()?);
    let line = text.lines().next().unwrap_or("").trim().to_owned();
    (!line.is_empty()).then_some(line)
}
