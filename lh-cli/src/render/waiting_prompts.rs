use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    app::state::SessionState,
    theme::Theme,
    ui::{
        glyphs::WAITING_GUTTER,
        text::{display_width, truncate_ellipsis},
    },
};

const MAX_ROWS: usize = 4;

pub(super) fn row_count(session: &SessionState) -> u16 {
    session.waiting_prompts().count().min(MAX_ROWS) as u16
}

pub(super) fn draw(frame: &mut Frame<'_>, session: &SessionState, area: Rect, theme: &Theme) {
    let prompts = session.waiting_prompts().collect::<Vec<_>>();
    let rows = usize::from(area.height);
    let shown = if prompts.len() > rows {
        rows.saturating_sub(1)
    } else {
        prompts.len()
    };
    let label = format!(" · {}", t!("app.prompt_queued"));
    let text_width = usize::from(area.width)
        .saturating_sub(display_width(WAITING_GUTTER) + display_width(&label) + 1);
    let mut lines = prompts
        .iter()
        .take(shown)
        .map(|prompt| {
            let text = crate::skills::display_text(prompt);
            let first_line = text.lines().next().unwrap_or_default();
            Line::from(vec![
                Span::styled(WAITING_GUTTER, Style::default().fg(theme.accent)),
                Span::styled(
                    truncate_ellipsis(first_line, text_width),
                    Style::default().fg(theme.text_muted),
                ),
                Span::styled(label.clone(), Style::default().fg(theme.text_faint)),
            ])
        })
        .collect::<Vec<_>>();
    if shown < prompts.len() {
        lines.push(Line::from(Span::styled(
            t!("app.more_prompts_queued", count = prompts.len() - shown).to_string(),
            Style::default().fg(theme.text_faint),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}
