//! The session picker: search titles, ids and first-message previews without
//! loading full histories. A child session opens only by explicit id, so the
//! picker lists parents (all sessions are parents until 2.7 adds children).

use lh_core::SessionListing;

use crate::selection::Selection;

pub struct SessionPicker {
    pub listings: Vec<SessionListing>,
    pub selection: Selection,
}

impl SessionPicker {
    pub fn new(listings: Vec<SessionListing>) -> Self {
        let labels = listings.iter().map(picker_label).collect();
        Self {
            listings,
            selection: Selection::new(labels),
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.selection.set_filter(filter);
    }

    pub fn move_up(&mut self) {
        self.selection.move_up();
    }

    pub fn move_down(&mut self) {
        self.selection.move_down();
    }

    pub fn selected(&self) -> Option<&SessionListing> {
        self.selection
            .selected_index()
            .and_then(|index| self.listings.get(index))
    }
}

fn picker_label(listing: &SessionListing) -> String {
    let title = listing
        .title
        .as_deref()
        .map(str::to_owned)
        .unwrap_or_else(|| rust_i18n::t!(super::strings::UNTITLED).to_string());
    let preview = listing.first_message.as_deref().unwrap_or("");
    format!("{title} · {} · {preview}", listing.id.as_str())
}