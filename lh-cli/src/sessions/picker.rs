use lh_core::api::session::SessionListing;

use crate::{composer::Editor, selection::Selection};

pub struct SessionPicker {
    pub listings: Vec<SessionListing>,
    pub selection: Selection,
    pub search_editor: Editor,
    pub scroll_offset: Option<usize>,
}

impl SessionPicker {
    pub fn new(listings: Vec<SessionListing>) -> Self {
        let labels = listings.iter().map(picker_label).collect();
        Self {
            listings,
            selection: Selection::new(labels),
            search_editor: Editor::new(),
            scroll_offset: None,
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.search_editor.set_text(filter);
        self.selection.set_filter(filter);
        self.scroll_offset = None;
    }

    pub fn sync_filter(&mut self) {
        self.selection.set_filter(&self.search_editor.text());
        self.scroll_offset = None;
    }

    pub fn move_up(&mut self) {
        self.selection.move_up();
        self.scroll_offset = None;
    }

    pub fn move_down(&mut self) {
        self.selection.move_down();
        self.scroll_offset = None;
    }

    pub fn move_page_up(&mut self) {
        self.selection.move_page_up(8);
        self.scroll_offset = None;
    }

    pub fn move_page_down(&mut self) {
        self.selection.move_page_down(8);
        self.scroll_offset = None;
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn selected(&self) -> Option<&SessionListing> {
        self.selection
            .selected_index()
            .and_then(|index| self.listings.get(index))
    }
}

pub(super) fn picker_label(listing: &SessionListing) -> String {
    let title = listing_title(listing);
    let preview = listing_preview(listing);
    match preview {
        Some(preview) => format!("{title}  {}  {preview}", listing.id.as_str()),
        None => format!("{title}  {}", listing.id.as_str()),
    }
}

pub(super) fn listing_title(listing: &SessionListing) -> String {
    listing
        .title
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map_or_else(
            || rust_i18n::t!(super::strings::UNTITLED).to_string(),
            |text| {
                crate::skills::display_text(text)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            },
        )
}

pub(super) fn listing_preview(listing: &SessionListing) -> Option<String> {
    listing
        .first_message
        .as_deref()
        .map(|text| {
            let display = crate::skills::display_text(text);
            display.lines().next().unwrap_or("").trim().to_owned()
        })
        .filter(|text| !text.is_empty() && !listing_title(listing).contains(text))
}
