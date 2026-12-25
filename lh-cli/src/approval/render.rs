use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    content::ActionDetails,
    strings::{
        ALWAYS, HINT_CHOOSE, HINT_CONFIRM, HINT_DENY, HINT_SCROLL, LINES_ABOVE, LINES_BELOW,
        LINES_LEFT_OUT,
    },
    view::ApprovalView,
};
use crate::{
    diff,
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, PinnedDockFrame, ScrollZone, ScrollbarZone, display_width,
        filled_style, glyphs::EMPTY_GUTTER, register_action_bar_keys, render_action_bar_with_hits,
        render_dock_with_pinned, wrap_line,
    },
    user_requests::{RequestFocus, focus_hints, position_label},
};

const MAX_DETAIL_LINES: usize = 5_000;
const FRAME_ROWS: usize = 4;

pub struct ApprovalDockSpec<'a> {
    pub area: Rect,
    pub view: &'a ApprovalView,
    pub waiting: usize,
    pub focus: RequestFocus,
    pub theme: &'a Theme,
    pub dragging_scrollbar: bool,
}

struct ChoiceRows {
    lines: Vec<Line<'static>>,
    hits: Vec<(usize, u16, u16, usize)>,
}

pub fn approval_dock_height(
    view: &ApprovalView,
    waiting: usize,
    width: usize,
    theme: &Theme,
) -> usize {
    let (_, body) = title_and_body(view, waiting, width, theme);
    let choices = render_choices(view, false, width, theme);
    let always = render_always(view, width, theme);
    body.len() + always.len() + choices.lines.len() + 1 + FRAME_ROWS
}

pub fn draw_approval_dock(
    frame: &mut Frame<'_>,
    spec: &ApprovalDockSpec<'_>,
    hit_map: &mut HitMap,
) {
    let ApprovalDockSpec {
        area,
        view,
        waiting,
        focus,
        theme,
        dragging_scrollbar,
    } = *spec;
    let width = area.width as usize;
    let (title_left, body) = title_and_body(view, waiting, width, theme);
    let choices = render_choices(view, focus == RequestFocus::Ready, width, theme);
    let mut pinned = render_always(view, width, theme);
    let middle_rows = (area.height as usize).saturating_sub(FRAME_ROWS);
    let fixed_rows = pinned.len() + choices.lines.len();
    let scrollable = body.len() + fixed_rows > middle_rows;
    if scrollable && middle_rows > fixed_rows + 1 {
        let visible = middle_rows - fixed_rows - 1;
        pinned.insert(0, hidden_lines(view.scroll, visible, body.len(), theme));
    } else if body.len() + fixed_rows < middle_rows {
        pinned.insert(0, Line::default());
    }
    let first_choice_row = pinned.len();
    pinned.extend(choices.lines);

    let owned_hints = action_hints(focus, scrollable);
    let hints: Vec<KeyHint<'_>> = owned_hints
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_dock_with_pinned(
        frame,
        area,
        PinnedDockFrame {
            title_left,
            title_right: position_label(waiting, theme),
            body,
            pinned_footer: pinned,
            bottom_line: action_bar.line.clone(),
            scroll: view.scroll,
            dragging_scrollbar,
        },
        theme,
        hit_map,
    );
    hit_map.push_scroll_zone(metrics.body_area, ScrollZone::OverlayPrimary);
    if let Some(scrollbar) = metrics.scrollbar {
        hit_map.push_scrollbar(
            ScrollbarZone::OverlayPrimary,
            scrollbar,
            metrics.body_area.height as usize,
        );
    }
    for (row, start, end, index) in choices.hits {
        let row = first_choice_row + row;
        if row < metrics.pinned_area.height as usize {
            hit_map.push_target(
                Rect::new(
                    metrics.pinned_area.x + start,
                    metrics.pinned_area.y + row as u16,
                    end - start,
                    1,
                ),
                HitTarget::ApprovalChoice(index),
            );
        }
    }
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
}

fn action_hints(focus: RequestFocus, scrollable: bool) -> Vec<(String, String)> {
    let scroll = scrollable.then_some(("↑↓", HINT_SCROLL));
    let answer: &[(&str, &str)] = match focus {
        RequestFocus::Elsewhere => return focus_hints(),
        RequestFocus::JustOpened => &[("←→", HINT_CHOOSE), ("esc", HINT_DENY)],
        RequestFocus::Ready => &[
            ("←→", HINT_CHOOSE),
            ("enter", HINT_CONFIRM),
            ("esc", HINT_DENY),
        ],
    };
    scroll
        .iter()
        .chain(answer)
        .map(|&(key, label)| (key.to_owned(), t!(label).to_string()))
        .collect()
}

fn title_and_body(
    view: &ApprovalView,
    waiting: usize,
    width: usize,
    theme: &Theme,
) -> (Vec<Span<'static>>, Vec<Line<'static>>) {
    let strong = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    let position_width = position_label(waiting, theme)
        .iter()
        .map(|span| display_width(&span.content) + 2)
        .sum::<usize>();
    let mut question = wrap_line(
        &visible_text(&view.question),
        width.saturating_sub(position_width + 2).max(8),
    )
    .into_iter();
    let title = question
        .next()
        .map_or_default(|segment| vec![Span::styled(segment, strong.fg(theme.warning))]);
    let text_width = width.saturating_sub(EMPTY_GUTTER.len() + 1).max(1);
    let indented = |segment: String, style: Style| {
        Line::from(vec![Span::raw(" "), Span::styled(segment, style)])
    };
    let mut body: Vec<Line<'static>> = question
        .map(|segment| indented(segment, strong.fg(theme.warning)))
        .collect();
    body.extend(
        wrap_line(&visible_text(&view.reason), text_width)
            .into_iter()
            .filter(|segment| !segment.is_empty())
            .map(|segment| indented(segment, Style::default().fg(theme.text_muted))),
    );
    let details = view.detail_lines(width.saturating_sub(1).max(4), theme);
    if !details.is_empty() {
        body.push(Line::default());
        body.extend(details.iter().cloned());
    }
    if let Some(place) = &view.place {
        body.extend(
            wrap_line(&visible_text(place), text_width)
                .into_iter()
                .map(|segment| indented(segment, Style::default().fg(theme.text_muted))),
        );
    }
    (title, body)
}

fn hidden_lines(scroll: usize, visible: usize, total: usize, theme: &Theme) -> Line<'static> {
    let last = total.saturating_sub(visible);
    let above = scroll.min(last);
    let below = last - above;
    let text = if below > 0 {
        t!(LINES_BELOW, count = below)
    } else {
        t!(LINES_ABOVE, count = above)
    };
    Line::styled(
        format!(" {text}"),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )
}

fn render_always(view: &ApprovalView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let Some(always) = &view.always else {
        return Vec::new();
    };
    wrap_line(
        &t!(ALWAYS, what = visible_text(always)),
        width.saturating_sub(2).max(1),
    )
    .into_iter()
    .map(|segment| Line::styled(format!(" {segment}"), Style::default().fg(theme.text_muted)))
    .collect()
}

fn render_choices(view: &ApprovalView, filled: bool, width: usize, theme: &Theme) -> ChoiceRows {
    let mut rows: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut hits = Vec::new();
    let mut used = 0usize;
    for (index, label) in view.choice_labels().enumerate() {
        let text = format!(" {} {label} ", index + 1);
        let item_width = display_width(&text);
        if used > 0 && used + 1 + item_width > width {
            rows.push(Vec::new());
            used = 0;
        }
        let row = rows.len() - 1;
        let start = if used == 0 { 0 } else { used + 1 };
        let Some(spans) = rows.last_mut() else {
            continue;
        };
        if used > 0 {
            spans.push(Span::raw(" "));
        }
        if filled && index == view.selected() {
            spans.push(Span::styled(text, filled_style(theme)));
        } else {
            spans.push(Span::styled(
                format!(" {} ", index + 1),
                Style::default().fg(theme.border),
            ));
            spans.push(Span::styled(
                format!("{label} "),
                Style::default().fg(theme.text),
            ));
        }
        used = start + item_width;
        hits.push((row, start as u16, used as u16, index));
    }
    ChoiceRows {
        lines: rows.into_iter().map(Line::from).collect(),
        hits,
    }
}

pub(super) fn render_details(
    details: &ActionDetails,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(text) = details.text() else {
        return Vec::new();
    };
    let total = text.lines().count();
    let shown = visible_text(
        &text
            .lines()
            .take(MAX_DETAIL_LINES)
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let inner = width.saturating_sub(2).max(1);
    let content: Vec<Line<'static>> = match details {
        ActionDetails::Diff(_) => diff::render_changes(&diff::parse(&shown), inner, theme),
        ActionDetails::None | ActionDetails::Text(_) => shown
            .lines()
            .flat_map(|line| wrap_line(line, inner))
            .map(|segment| Line::styled(segment, Style::default().fg(theme.text_strong)))
            .collect(),
    };
    let left_out = total.saturating_sub(MAX_DETAIL_LINES);
    content
        .into_iter()
        .chain((left_out > 0).then(|| {
            Line::styled(
                t!(LINES_LEFT_OUT, count = left_out).to_string(),
                Style::default().fg(theme.warning),
            )
        }))
        .map(|line| {
            let mut spans = vec![Span::raw(" ")];
            spans.extend(
                line.spans
                    .into_iter()
                    .map(|span| Span::styled(span.content, line.style.patch(span.style))),
            );
            Line::from(spans)
        })
        .collect()
}

fn visible_text(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\n' => shown.push('\n'),
            '\t' => shown.push_str("    "),
            hidden if hidden.is_control() || is_invisible(hidden) => {
                shown.extend(hidden.escape_unicode());
            }
            visible => shown.push(visible),
        }
    }
    shown
}

fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
    )
}
