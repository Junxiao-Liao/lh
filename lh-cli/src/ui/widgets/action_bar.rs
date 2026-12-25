use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::ui::{HitMap, HitTarget, glyphs::EMPTY_GUTTER, text::truncate_ellipsis};
use crate::{terminal::Key, theme::Theme, transcript::display_width};

const SEPARATOR: &str = " · ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyHint<'a> {
    pub key: &'a str,
    pub label: &'a str,
}

pub struct RenderedActionBar {
    pub line: Line<'static>,
    pub hint_ranges: Vec<(u16, u16, usize)>,
}

pub fn render_action_bar(hints: &[KeyHint<'_>], width: usize, theme: &Theme) -> Line<'static> {
    render_action_bar_with_hits(hints, width, theme).line
}

pub fn render_action_bar_with_hits(
    hints: &[KeyHint<'_>],
    width: usize,
    theme: &Theme,
) -> RenderedActionBar {
    if width == 0 {
        return RenderedActionBar {
            line: Line::default(),
            hint_ranges: Vec::new(),
        };
    }
    let key_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default().fg(theme.text_muted);

    let mut spans = vec![Span::styled(EMPTY_GUTTER, Style::default())];
    let mut hint_ranges = Vec::new();
    let mut left_width = display_width(EMPTY_GUTTER);
    let right_limit = width.saturating_sub(1).max(1);

    let shown = hints_that_fit(hints, right_limit.saturating_sub(left_width));
    for (position, index) in shown.iter().copied().enumerate() {
        let Some(hint) = hints.get(index) else {
            continue;
        };
        let sep = if position == 0 { "" } else { SEPARATOR };
        let pair_width =
            display_width(sep) + display_width(hint.key) + 1 + display_width(hint.label);
        if !sep.is_empty() {
            spans.push(Span::styled(sep, Style::default().fg(theme.text_faint)));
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
            break;
        }
        let start = left_width + display_width(sep);
        spans.push(Span::styled(hint.key.to_owned(), key_style));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.label.to_owned(), label_style));
        left_width += pair_width;
        hint_ranges.push((column16(start), column16(left_width), index));
    }

    let hides_an_action = hints
        .iter()
        .enumerate()
        .any(|(index, hint)| !shown.contains(&index) && !moves_only(hint.key));
    if hides_an_action && left_width + 2 <= right_limit {
        spans.push(Span::styled(" …", Style::default().fg(theme.text_faint)));
    }

    RenderedActionBar {
        line: Line::from(spans),
        hint_ranges,
    }
}

fn moves_only(key: &str) -> bool {
    matches!(key, "↑↓" | "←→" | "←→/↑↓" | "pgup/pgdn")
}

fn order_of_need(key: &str) -> usize {
    if key == "esc" || key.contains("enter") {
        0
    } else if moves_only(key) {
        2
    } else {
        1
    }
}

fn hints_that_fit(hints: &[KeyHint<'_>], room: usize) -> Vec<usize> {
    let mut shown: Vec<usize> = Vec::new();
    let mut used = 0usize;
    for need in 0..=2 {
        for (index, hint) in hints.iter().enumerate() {
            if order_of_need(hint.key) != need {
                continue;
            }
            let width = display_width(hint.key) + 1 + display_width(hint.label);
            let separator = if shown.is_empty() {
                0
            } else {
                display_width(SEPARATOR)
            };
            if used + separator + width <= room || shown.is_empty() {
                shown.push(index);
                used += separator + width;
            }
        }
    }
    shown.sort_unstable();
    shown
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
        "ctrl+s" => Some(Key::Ctrl('s')),
        "ctrl+r" => Some(Key::Ctrl('r')),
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
}
