#![allow(clippy::unwrap_used)]

#[path = "tui_screens/commands_and_files.rs"]
mod commands_and_files;
#[path = "tui_screens/forms.rs"]
mod forms;
#[path = "tui_screens/lists.rs"]
mod lists;
#[path = "tui_screens/settings.rs"]
mod settings;
#[path = "tui_screens/tasks.rs"]
mod tasks;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, line_containing};

pub(crate) const DOWN: &str = "\x1b[B";
pub(crate) const RIGHT: &str = "\x1b[C";
pub(crate) const LEFT: &str = "\x1b[D";
pub(crate) const HOME: &str = "\x1b[H";
pub(crate) const END: &str = "\x1b[F";
pub(crate) const ESC: &str = "\x1b";
pub(crate) const CTRL_S: &str = "\x13";
pub(crate) const CTRL_C: &str = "\x03";
pub(crate) const SHIFT_TAB: &str = "\x1b[Z";

pub(crate) fn configured(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.configured_mock();
    fixture
}

pub(crate) fn press(pty: &mut Pty, keys: &str) {
    pty.write(keys).unwrap();
}

pub(crate) fn selected_row(screen: &str) -> &str {
    line_containing(screen, "▶ ").unwrap_or_default()
}
