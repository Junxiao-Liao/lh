mod child_actions;
mod dock_item;
mod footer;
mod output;
mod render;
mod strings;

use child_actions::{can_cancel, can_resume};
pub use dock_item::DockItem;
pub use footer::FooterState;
pub use output::TaskOutput;
pub use render::{
    FooterRenderSpec, RenderedFooter, footer_height, footer_lines, output_lines, state_note,
};
