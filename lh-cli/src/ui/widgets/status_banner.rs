use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::ui::glyphs::{EMPTY_GUTTER, FAIL, INFO, OK, WARN};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusBannerTone {
    Info,
    Success,
    Warning,
    Error,
}

pub fn render_status_banner(
    text: &str,
    tone: StatusBannerTone,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if width == 0 || text.trim().is_empty() {
        return Vec::new();
    }
    let (marker, color) = match tone {
        StatusBannerTone::Info => (INFO, theme.accent),
        StatusBannerTone::Success => (OK, theme.success),
        StatusBannerTone::Warning => (WARN, theme.warning),
        StatusBannerTone::Error => (FAIL, theme.error),
    };
    let prefix = format!("{EMPTY_GUTTER}{marker} ");
    let content_width = width.saturating_sub(display_width(&prefix)).max(8);
    let wrapped = wrap_line(text.trim(), content_width);
    let mut lines = Vec::new();
    for (index, segment) in wrapped.into_iter().enumerate() {
        let marker_text = if index == 0 {
            prefix.clone()
        } else {
            " ".repeat(display_width(&prefix))
        };
        lines.push(Line::from(vec![
            Span::styled(
                marker_text,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                segment,
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::ITALIC),
            ),
        ]));
    }
    lines
}
