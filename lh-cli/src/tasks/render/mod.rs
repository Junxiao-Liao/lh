mod focused_footer;
mod footer;
mod output;
mod row;

use lh_core::api::session::TaskState;

pub(crate) use self::focused_footer::detail_rows;
pub use self::{
    footer::{FooterRenderSpec, RenderedFooter, footer_lines},
    output::output_lines,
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
