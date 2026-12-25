mod block;
mod code_fence;
mod copy_text;
mod drag_selection;
mod export;
mod from_entries;
mod markdown;
mod model;
mod render;
mod rendered_line;
pub mod strings;
mod table;
mod tool_summary;

pub use block::{Block, BlockId};
pub use copy_text::{line_selection, trim_copied_edges, word_selection};
pub use drag_selection::{DragSelection, apply_highlight, extract_markdown};
pub use export::transcript_markdown;
pub use from_entries::{
    delivered_input_block, entries_to_blocks, show_as_running, subtask_report_block,
};
pub use markdown::{
    char_display_width, display_width, markdown_lines, render_markdown, wrap_line, wrap_with_joins,
};
pub use model::{DEFAULT_BLOCK_LIMIT, Transcript};
pub use render::{
    RenderCache, RenderedLineIndex, RenderedViewport, ViewportSpec, render_viewport, total_lines,
};
pub use rendered_line::RenderedLine;
pub use tool_summary::{backgroundable_tool, finished_outcome_glyph, summarize_tool};
