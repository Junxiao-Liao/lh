use lh_core::SessionListing;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{render::selection_lines_windowed, selection::Selection, theme::Theme};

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

    pub fn move_page_up(&mut self) {
        self.selection.move_page_up(8);
    }

    pub fn move_page_down(&mut self) {
        self.selection.move_page_down(8);
    }

    pub fn selected(&self) -> Option<&SessionListing> {
        self.selection
            .selected_index()
            .and_then(|index| self.listings.get(index))
    }
}

pub fn render_picker(
    picker: &SessionPicker,
    _width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::styled(
            "search: ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{}_", picker.selection.filter()),
            Style::default().fg(theme.text_strong),
        ),
    ])];
    lines.push(Line::default());
    if picker.listings.is_empty() {
        lines.push(Line::from(Span::styled(
            "No previous sessions in this workspace.",
            Style::default().fg(theme.text_muted),
        )));
        return lines;
    }
    if picker.selection.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("No sessions match '{}'.", picker.selection.filter()),
            Style::default().fg(theme.warning),
        )));
        return lines;
    }
    lines.extend(selection_lines_windowed(&picker.selection, list_budget, theme));
    lines
}

fn picker_label(listing: &SessionListing) -> String {
    let title = listing
        .title
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| rust_i18n::t!(super::strings::UNTITLED).to_string());
    let preview = listing
        .first_message
        .as_deref()
        .map(|text| text.lines().next().unwrap_or("").trim())
        .filter(|text| !text.is_empty());
    match preview {
        Some(preview) => format!("{title} · {} · {preview}", listing.id.as_str()),
        None => format!("{title} · {}", listing.id.as_str()),
    }
}
