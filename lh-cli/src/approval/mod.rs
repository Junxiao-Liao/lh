mod answerer;
mod content;
mod hidden_characters;
mod render;
mod strings;
mod view;

pub use answerer::{ApprovalChannel, ApprovalRequest, InteractiveAnswerer, always_key};
pub use content::{
    ActionContent, ActionDetails, describe_action, describe_always, describe_saved_permission,
};
pub use hidden_characters::visible_text;
pub use render::{ApprovalDockSpec, approval_dock_height, draw_approval_dock};
pub use view::ApprovalView;
