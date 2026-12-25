mod focused_footer;
mod footer;
mod output;
mod row;

use lh_core::api::session::TaskState;

pub use self::{
    footer::{FooterRenderSpec, RenderedFooter, footer_height, footer_lines},
    output::{output_lines, state_note},
};
use crate::theme::Theme;

pub(super) fn status_color(state: TaskState, theme: &Theme) -> ratatui::style::Color {
    match state {
        TaskState::Running => theme.accent,
        TaskState::Queued => theme.text_muted,
        TaskState::Completed => theme.success,
        TaskState::Failed => theme.error,
        TaskState::Interrupted => theme.warning,
        TaskState::Unknown => theme.text_muted,
    }
}
