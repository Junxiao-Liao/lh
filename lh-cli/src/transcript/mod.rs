//! The transcript: block vocabulary, the bounded model, markdown degradation
//! and cached viewport rendering.

mod block;
mod markdown;
mod model;
mod render;
mod strings;

pub use block::{Block, ToolStatus};
pub use markdown::{display_width, markdown_lines, wrap_line};
pub use model::{DEFAULT_BLOCK_LIMIT, Transcript};
pub use render::{RenderCache, render_viewport, total_lines};