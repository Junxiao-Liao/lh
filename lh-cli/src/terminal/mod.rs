mod clipboard;
mod key;
mod key_decode;
mod raw_mode;

pub use clipboard::copy_text;
pub use key::{Input, Key, MouseAction, MouseInput};
pub use key_decode::decode;
pub use raw_mode::{RawMode, set_mouse_capture};
