use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{glyphs::EMPTY_GUTTER, screen::truncate_ellipsis};
use crate::{theme::Theme, transcript::display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyHint<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

pub fn render_action_bar(
    hints: &[KeyHint<'_>],
    show_keys_shortcut: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let key_style = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default().fg(theme.text_muted);
    let shortcut_key_style = Style::default().fg(theme.text_strong);
    let shortcut_label_style = Style::default().fg(theme.text_faint);

    let shortcut_width = if show_keys_shortcut {
        display_width("? keys")
    } else {
        0
    };

    let mut spans = vec![Span::styled(EMPTY_GUTTER, Style::default())];
    let mut left_width = display_width(EMPTY_GUTTER);
    let right_limit = width.saturating_sub(1).max(1);

    for (index, hint) in hints.iter().take(4).enumerate() {
        let sep = if index == 0 { "" } else { "   " };
        let pair_width =
            display_width(sep) + display_width(hint.key) + 1 + display_width(hint.label);
        if index > 0 && left_width + pair_width > right_limit {
            break;
        }
        if !sep.is_empty() {
            spans.push(Span::raw(sep.to_owned()));
        }
        if left_width + pair_width > right_limit {
            let budget = right_limit.saturating_sub(left_width);
            let combined = format!("{} {}", hint.key, hint.label);
            let clipped = truncate_ellipsis(&combined, budget);
            left_width += display_width(&clipped);
            spans.push(Span::styled(clipped, label_style));
            break;
        }
        spans.push(Span::styled(hint.key.to_owned(), key_style));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.label.to_owned(), label_style));
        left_width += pair_width;
    }

    if show_keys_shortcut && left_width + 2 + shortcut_width <= right_limit {
        let gap = right_limit - left_width - shortcut_width;
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled("?", shortcut_key_style));
        spans.push(Span::styled(" keys", shortcut_label_style));
    }

    Line::from(spans)
}
