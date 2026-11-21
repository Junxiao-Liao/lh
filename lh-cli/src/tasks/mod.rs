//! The background-task surface: the footer field below the composer and the
//! expanded read-only output view. The engine owns the tasks; this feature
//! renders them and navigates the field.

mod footer;
mod render;
mod strings;

pub use footer::FooterState;
pub use render::{footer_lines, output_lines};