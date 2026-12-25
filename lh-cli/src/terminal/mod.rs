mod clipboard;
mod colors;
pub(crate) mod crash_log;
mod hidden_input;
mod key;
mod key_decode;
mod raw_mode;
mod screen_selection;

pub use clipboard::copy_text;
pub use colors::{colors_unwanted, drop_unwanted_colors, keep_text_attributes};
pub use crash_log::install_panic_hook;
pub(crate) use crash_log::set_crash_session_directory;
pub use hidden_input::read_hidden_line;
pub use key::{Input, Key, MouseAction, MouseInput};
pub use key_decode::decode;
pub use raw_mode::RawMode;
pub use screen_selection::{ScreenSelection, apply_screen_highlight, extract_screen_text};
