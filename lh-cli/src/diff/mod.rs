//! Diff review: unified diff parsing and rendering with gutters and intra-line
//! emphasis.

mod parse;
mod render;

pub use parse::{Diff, DiffLine, FileDiff, Hunk, LineKind, is_unified_diff, parse};
pub use render::render;