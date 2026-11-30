use lh_core::SessionListing;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

use crate::{
    composer::Editor,
    login::render_inline_field,
    render::selection_lines_windowed,
    selection::Selection,
    theme::Theme,
    ui::{Callout, CalloutTone, KeyHint, render_callout},
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![
        KeyHint {
            key: "enter",
            label: "open",
        },
        KeyHint {
            key: "esc",
            label: "close",
        },
    ]
}

pub struct SessionPicker {
    pub listings: Vec<SessionListing>,
    pub selection: Selection,
    pub search_editor: Editor,
}

impl SessionPicker {
    pub fn new(listings: Vec<SessionListing>) -> Self {
        let labels = listings.iter().map(picker_label).collect();
        Self {
            listings,
            selection: Selection::new(labels),
            search_editor: Editor::new(),
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.search_editor.set_text(filter);
        self.selection.set_filter(filter);
    }

    pub fn sync_filter(&mut self) {
        self.selection.set_filter(&self.search_editor.text());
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
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = vec![render_inline_field(
        "search: ",
        &picker.search_editor,
        false,
        width,
        theme,
    )];
    lines.push(Line::default());
    if picker.listings.is_empty() {
        lines.extend(render_callout(
            &Callout {
                tone: CalloutTone::Info,
                title: None,
                body: "No previous sessions in this workspace.",
            },
            width,
            theme,
        ));
        return (lines, Some((0, 8)));
    }
    if picker.selection.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("No sessions match '{}'.", picker.selection.filter()),
            Style::default().fg(theme.warning),
        )));
        return (lines, Some((0, 8)));
    }
    lines.extend(selection_lines_windowed(&picker.selection, list_budget, theme));
    (lines, Some((0, 8)))
}

fn picker_label(listing: &SessionListing) -> String {
    let title = listing
        .title
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map(|text| crate::skills::display_text(text).into_owned())
        .unwrap_or_else(|| rust_i18n::t!(super::strings::UNTITLED).to_string());
    let preview = listing
        .first_message
        .as_deref()
        .map(|text| {
            let display = crate::skills::display_text(text);
            display.lines().next().unwrap_or("").trim().to_owned()
        })
        .filter(|text| !text.is_empty());
    match preview {
        Some(preview) => format!("{title}  {}  {preview}", listing.id.as_str()),
        None => format!("{title}  {}", listing.id.as_str()),
    }
}
