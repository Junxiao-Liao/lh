//! Approvals: the interactive answerer bridge, the deny-first modal state and
//! its rendering.

mod answerer;
mod render;
mod strings;
mod view;

pub use answerer::{ApprovalChannel, ApprovalRequest, InteractiveAnswerer};
pub use render::render;
pub use view::ApprovalView;