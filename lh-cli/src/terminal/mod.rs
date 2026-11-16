//! Terminal input and mode handling. The vocabulary and decoder are pure; the
//! raw-mode guard is the I/O boundary.

mod key;
mod key_decode;
mod raw_mode;

pub use key::{Input, Key};
pub use key_decode::decode;
pub use raw_mode::RawMode;