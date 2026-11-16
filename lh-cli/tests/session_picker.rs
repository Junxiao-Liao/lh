#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::sessions::SessionPicker;
use lh_core::{SessionId, SessionListing, TimestampMs};

fn listing(id: &str, title: &str, preview: &str) -> SessionListing {
    SessionListing {
        id: SessionId::new(id).unwrap(),
        title: Some(title.to_owned()),
        created_at: TimestampMs(1),
        updated_at: TimestampMs(1),
        first_message: Some(preview.to_owned()),
    }
}

#[test]
fn the_picker_searches_titles_ids_and_previews() {
    let picker = SessionPicker::new(vec![
        listing("alpha", "Refactor the parser", "how do I parse"),
        listing("beta", "Fix the bug", "something broke"),
    ]);
    assert_eq!(picker.selection.len(), 2);

    let mut picker = picker;
    picker.set_filter("parser");
    assert_eq!(picker.selection.len(), 1);
    assert_eq!(picker.selected().unwrap().id.as_str(), "alpha");

    picker.set_filter("beta");
    assert_eq!(picker.selected().unwrap().id.as_str(), "beta");

    picker.set_filter("something broke");
    assert_eq!(picker.selected().unwrap().id.as_str(), "beta");

    picker.set_filter("no-match");
    assert!(picker.selected().is_none());
}

#[test]
fn arrow_selection_wraps() {
    let mut picker = SessionPicker::new(vec![
        listing("a", "A", "x"),
        listing("b", "B", "y"),
    ]);
    picker.move_up();
    assert_eq!(picker.selected().unwrap().id.as_str(), "b");
    picker.move_down();
    assert_eq!(picker.selected().unwrap().id.as_str(), "a");
}