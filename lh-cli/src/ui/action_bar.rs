use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{HitMap, HitTarget, glyphs::EMPTY_GUTTER, text::truncate_ellipsis};
use crate::{terminal::Key, theme::Theme, transcript::display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyHint<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

pub struct RenderedActionBar {
    pub line: Line<'static>,
    pub hint_ranges: Vec<(u16, u16, usize)>,
    pub help_range: Option<(u16, u16)>,
}

pub fn render_action_bar(
    hints: &[KeyHint<'_>],
    show_keys_shortcut: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    render_action_bar_with_hits(hints, show_keys_shortcut, width, theme).line
}

pub fn render_action_bar_with_hits(
    hints: &[KeyHint<'_>],
    show_keys_shortcut: bool,
    width: usize,
    theme: &Theme,
) -> RenderedActionBar {
    if width == 0 {
        return RenderedActionBar {
            line: Line::default(),
            hint_ranges: Vec::new(),
            help_range: None,
        };
    }
    let key_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default().fg(theme.text_muted);
    let shortcut_label_style = Style::default().fg(theme.text_faint);

    let shortcut_width = if show_keys_shortcut {
        display_width("? keys")
    } else {
        0
    };

    let mut spans = vec![Span::styled(EMPTY_GUTTER, Style::default())];
    let mut hint_ranges = Vec::new();
    let mut left_width = display_width(EMPTY_GUTTER);
    let right_limit = width.saturating_sub(1).max(1);

    let mut truncated = false;
    for (index, hint) in hints.iter().enumerate() {
        let sep = if index == 0 { "" } else { "   " };
        let pair_width =
            display_width(sep) + display_width(hint.key) + 1 + display_width(hint.label);
        if index > 0 && left_width + pair_width > right_limit {
            truncated = true;
            break;
        }
        if !sep.is_empty() {
            spans.push(Span::raw(sep.to_owned()));
        }
        if left_width + pair_width > right_limit {
            let start = left_width + display_width(sep);
            let budget = right_limit.saturating_sub(start);
            let clipped_key = truncate_ellipsis(hint.key, budget);
            let key_columns = display_width(&clipped_key);
            let mut end = start;
            if key_columns > 0 {
                spans.push(Span::styled(clipped_key, key_style));
                end += key_columns;
            }
            if key_columns == display_width(hint.key) && end + 1 < right_limit {
                spans.push(Span::raw(" "));
                end += 1;
                let label_budget = right_limit.saturating_sub(end);
                let clipped_label = truncate_ellipsis(hint.label, label_budget);
                let label_columns = display_width(&clipped_label);
                if label_columns > 0 {
                    spans.push(Span::styled(clipped_label, label_style));
                    end += label_columns;
                }
            }
            hint_ranges.push((column16(start), column16(end), index));
            left_width = end;
            truncated = true;
            break;
        }
        let start = left_width + display_width(sep);
        spans.push(Span::styled(hint.key.to_owned(), key_style));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.label.to_owned(), label_style));
        left_width += pair_width;
        hint_ranges.push((column16(start), column16(left_width), index));
    }

    if truncated && left_width + 2 <= right_limit {
        spans.push(Span::styled(" …", shortcut_label_style));
        left_width += 2;
    }

    let mut help_range = None;
    if show_keys_shortcut && left_width + 2 + shortcut_width <= right_limit {
        let gap = right_limit - left_width - shortcut_width;
        spans.push(Span::raw(" ".repeat(gap)));
        let start = right_limit - shortcut_width;
        spans.push(Span::styled("?", key_style));
        spans.push(Span::styled(" keys", shortcut_label_style));
        help_range = Some((column16(start), column16(right_limit)));
    }

    RenderedActionBar {
        line: Line::from(spans),
        hint_ranges,
        help_range,
    }
}

fn column16(column: usize) -> u16 {
    u16::try_from(column).unwrap_or(u16::MAX)
}

fn key_hint_terminal_key(key: &str) -> Option<Key> {
    match key {
        "enter" => Some(Key::Enter),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "esc" => Some(Key::Esc),
        "tab" => Some(Key::Tab),
        "backtab" => Some(Key::BackTab),
        "space" | "space/enter" => Some(Key::Char(' ')),
        "ctrl+u" => Some(Key::Ctrl('u')),
        "ctrl+s" => Some(Key::Ctrl('s')),
        "ctrl+k" => Some(Key::Ctrl('k')),
        "ctrl+r" => Some(Key::Ctrl('r')),
        "ctrl+enter" => Some(Key::CtrlEnter),
        "/" => Some(Key::Char('/')),
        "?" => Some(Key::Char('?')),
        "a" => Some(Key::Char('a')),
        "d" => Some(Key::Char('d')),
        "n" => Some(Key::Char('n')),
        "p" => Some(Key::Char('p')),
        "r" => Some(Key::Char('r')),
        _ => None,
    }
}

pub fn register_action_bar_keys(
    area: Rect,
    row: u16,
    action_bar: &RenderedActionBar,
    hints: &[KeyHint<'_>],
    hit_map: &mut HitMap,
) {
    if area.height < 3 {
        return;
    }
    for (start, end, index) in &action_bar.hint_ranges {
        let Some(hint) = hints.get(*index) else {
            continue;
        };
        let width = end.saturating_sub(*start);
        if width == 0 {
            continue;
        }
        let base_x = area.x.saturating_add(*start);
        match hint.key {
            "↑↓" => {
                let half = width / 2;
                hit_map.push_target(
                    Rect::new(base_x, row, half.max(1), 1),
                    HitTarget::OverlayKey(Key::Up),
                );
                hit_map.push_target(
                    Rect::new(
                        base_x.saturating_add(half),
                        row,
                        width.saturating_sub(half).max(1),
                        1,
                    ),
                    HitTarget::OverlayKey(Key::Down),
                );
            }
            "←→" => {
                let half = width / 2;
                hit_map.push_target(
                    Rect::new(base_x, row, half.max(1), 1),
                    HitTarget::OverlayKey(Key::Left),
                );
                hit_map.push_target(
                    Rect::new(
                        base_x.saturating_add(half),
                        row,
                        width.saturating_sub(half).max(1),
                        1,
                    ),
                    HitTarget::OverlayKey(Key::Right),
                );
            }
            "←→/↑↓" => {
                let quarter = width / 4;
                for (offset, key) in [
                    (0, Key::Left),
                    (quarter, Key::Right),
                    (quarter * 2, Key::Up),
                    (quarter * 3, Key::Down),
                ] {
                    hit_map.push_target(
                        Rect::new(base_x.saturating_add(offset), row, quarter.max(1), 1),
                        HitTarget::OverlayKey(key),
                    );
                }
            }
            _ => {
                if let Some(key) = key_hint_terminal_key(hint.key) {
                    hit_map
                        .push_target(Rect::new(base_x, row, width, 1), HitTarget::OverlayKey(key));
                }
            }
        }
    }
    if let Some((start, end)) = action_bar.help_range {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(start),
                row,
                end.saturating_sub(start),
                1,
            ),
            HitTarget::OverlayKey(Key::Char('?')),
        );
    }
}
