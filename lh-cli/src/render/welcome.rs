use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    app::state::AppState,
    models::effort_name,
    status_line::mode_style,
    strings,
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, HitMap, HitTarget, PanelTone, box_lines, glyphs::spinner,
        render_callout, spans_display_width, truncate_ellipsis, truncate_spans_ellipsis,
    },
};

const QUICK_COMMANDS: &[(&str, &str)] = &[
    ("/model", "welcome.command_model"),
    ("/config", "welcome.command_config"),
    ("/skills", "welcome.command_skills"),
    ("/tree", "welcome.command_tree"),
    ("/resume", "welcome.command_resume"),
    ("/help", "welcome.command_help"),
];
const CARD_MAX_WIDTH: usize = 80;
const CARD_FRAME_COLS: usize = 4;

struct QuickRow {
    line: Line<'static>,
    hits: Vec<(usize, usize, &'static str)>,
}

struct WelcomeCardLayout {
    lines: Vec<Line<'static>>,
    quick_start_offset: usize,
    quick_rows: Vec<QuickRow>,
    item_width: usize,
    two_columns: bool,
}

pub(super) fn draw_opening(frame: &mut Frame<'_>, state: &AppState, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let accent = Style::default().fg(state.theme.accent);
    let spans = vec![
        Span::styled("lh", accent.add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(spinner(state.tick), accent),
    ];
    let text_width = spans_display_width(&spans).min(area.width as usize) as u16;
    let x = area.x + area.width.saturating_sub(text_width) / 2;
    let y = area.y + area.height / 2;
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(x, y, text_width, 1),
    );
}

pub(super) fn draw_welcome(
    frame: &mut Frame<'_>,
    state: &AppState,
    area: Rect,
    hit_map: &mut HitMap,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let theme = &state.theme;
    let (width, height) = (area.width as usize, area.height as usize);
    let card_width = if width >= 20 {
        width.saturating_sub(2).min(CARD_MAX_WIDTH)
    } else {
        width
    };
    let no_model = t!("app.no_model").to_string();
    let model = state
        .active_session()
        .map_or(no_model.as_str(), |session| session.model.as_str());
    let has_model = model != no_model && !model.is_empty();
    let callout_lines =
        build_callout_lines(!state.providers.is_empty(), has_model, card_width, theme);
    let callout_len = callout_lines.len();
    let inner_width = card_width.saturating_sub(CARD_FRAME_COLS).max(1);
    let mut callout_gap = usize::from(callout_len > 0);
    let mut card = build_welcome_card(
        state,
        inner_width,
        false,
        state.ultracode_keyword,
        has_model,
        model,
    );
    if card.lines.len() + 2 + callout_gap + callout_len > height {
        card = build_welcome_card(
            state,
            inner_width,
            true,
            state.ultracode_keyword,
            has_model,
            model,
        );
    }
    if card.lines.len() + 2 + callout_gap + callout_len > height && state.ultracode_keyword {
        card = build_welcome_card(state, inner_width, true, false, has_model, model);
    }
    if card.lines.len() + 2 + callout_gap + callout_len > height {
        callout_gap = 0;
    }

    let boxed = box_lines(
        None,
        None,
        std::mem::take(&mut card.lines),
        card_width,
        false,
        PanelTone::Default,
        theme,
    );
    let card_height = boxed.len();
    let total_height = card_height + callout_gap + callout_len;
    let card_x = area.x + area.width.saturating_sub(card_width as u16) / 2;
    let start_y = area.y + area.height.saturating_sub(total_height.min(height) as u16) / 2;
    let visible_card_height = card_height.min(area.bottom().saturating_sub(start_y) as usize);
    let card_rect = Rect::new(
        card_x,
        start_y,
        card_width as u16,
        visible_card_height as u16,
    );
    frame.render_widget(Paragraph::new(boxed), card_rect);
    register_card_hits(area, card_rect, card_width, inner_width, &card, hit_map);

    let callout_y = start_y.saturating_add((visible_card_height + callout_gap) as u16);
    if callout_len > 0 && callout_y < area.bottom() {
        let visible_callout = callout_len.min(area.bottom().saturating_sub(callout_y) as usize);
        let callout_rect = Rect::new(card_x, callout_y, card_width as u16, visible_callout as u16);
        frame.render_widget(Paragraph::new(callout_lines), callout_rect);
        hit_map.push_selection_region(callout_rect.intersection(area));
    }
}

fn build_welcome_card(
    state: &AppState,
    inner_width: usize,
    compact: bool,
    show_ultracode: bool,
    has_model: bool,
    model: &str,
) -> WelcomeCardLayout {
    let theme = &state.theme;
    let mut lines = vec![brand_row(state, inner_width, theme)];
    lines.extend(summary_rows(state, inner_width, has_model, model, theme));
    if !compact {
        lines.push(Line::default());
    }
    lines.push(Line::from(Span::styled(
        truncate_ellipsis(t!("welcome.quick_start").as_ref(), inner_width),
        Style::default()
            .fg(theme.title)
            .add_modifier(Modifier::BOLD),
    )));
    let quick_start_offset = lines.len();
    let (quick_rows, item_width, two_columns) = quick_rows(inner_width, theme);
    lines.extend(quick_rows.iter().map(|row| row.line.clone()));
    if show_ultracode {
        if !compact {
            lines.push(Line::default());
        }
        lines.push(Line::from(fit_spans(
            vec![
                Span::styled(
                    "ultracode",
                    Style::default()
                        .fg(theme.accent_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("  "),
                Span::styled(
                    t!(strings::WELCOME_ULTRACODE_TIP).to_string(),
                    Style::default().fg(theme.text_muted),
                ),
            ],
            inner_width,
        )));
    }
    WelcomeCardLayout {
        lines,
        quick_start_offset,
        quick_rows,
        item_width,
        two_columns,
    }
}

fn brand_row(state: &AppState, inner_width: usize, theme: &Theme) -> Line<'static> {
    let left_spans = vec![
        Span::styled(
            "lh",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {}", crate::update::current_version()),
            Style::default().fg(theme.text_muted),
        ),
    ];
    let mut right_spans = vec![Span::styled(
        state.workspace_name.clone(),
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD),
    )];
    if let Some(branch) = state.git_branch.as_deref() {
        right_spans.push(Span::styled(" · ", Style::default().fg(theme.text_faint)));
        right_spans.push(Span::styled(
            branch.to_owned(),
            Style::default().fg(theme.accent_secondary),
        ));
    }
    compose_split_row(left_spans, right_spans, inner_width)
}

fn summary_rows(
    state: &AppState,
    inner_width: usize,
    has_model: bool,
    model: &str,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let label_style = Style::default().fg(theme.text_faint);
    let short_model = model.split_once('/').map_or(model, |(_, rest)| rest);
    let effort = state
        .active_session()
        .and_then(|session| effort_name(state.thinking, &session.effort_levels))
        .filter(|value| !value.is_empty() && value != "off");
    let mut model_spans = vec![
        Span::styled(
            format!("{}  ", t!(strings::WELCOME_MODEL_LABEL)),
            label_style,
        ),
        Span::styled(
            short_model.to_owned(),
            Style::default().fg(if has_model { theme.text } else { theme.warning }),
        ),
    ];
    if let Some(effort_value) = effort {
        model_spans.push(Span::styled(
            format!(" · {effort_value}"),
            Style::default().fg(theme.text_muted),
        ));
    }
    let mode_spans = vec![
        Span::styled(
            format!("{}  ", t!(strings::WELCOME_MODE_LABEL)),
            label_style,
        ),
        Span::styled(state.mode.clone(), mode_style(&state.mode, theme)),
    ];
    let (model_w, mode_w) = (
        spans_display_width(&model_spans),
        spans_display_width(&mode_spans),
    );
    if model_w + 2 + mode_w <= inner_width {
        model_spans.push(Span::raw(" ".repeat(inner_width - model_w - mode_w)));
        model_spans.extend(mode_spans);
        vec![Line::from(model_spans)]
    } else {
        vec![
            Line::from(fit_spans(model_spans, inner_width)),
            Line::from(fit_spans(mode_spans, inner_width)),
        ]
    }
}

fn compose_split_row(
    mut left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
) -> Line<'static> {
    let (left_w, right_w) = (spans_display_width(&left), spans_display_width(&right));
    if left_w + 2 + right_w <= width {
        left.push(Span::raw(" ".repeat(width - left_w - right_w)));
        left.extend(right);
        return Line::from(left);
    }
    let right_budget = width.saturating_sub(left_w + 2);
    if right_budget >= 4 {
        let fitted = fit_spans(right, right_budget);
        let fitted_w = spans_display_width(&fitted);
        left.push(Span::raw(
            " ".repeat(width.saturating_sub(left_w + fitted_w)),
        ));
        left.extend(fitted);
        return Line::from(left);
    }
    Line::from(fit_spans(left, width))
}

fn fit_spans(spans: Vec<Span<'static>>, max_width: usize) -> Vec<Span<'static>> {
    if spans_display_width(&spans) <= max_width {
        spans
    } else {
        truncate_spans_ellipsis(spans, max_width)
    }
}

fn build_callout_lines(
    has_providers: bool,
    has_model: bool,
    card_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let (tone, title_key, body_key) = if !has_providers {
        (
            CalloutTone::Warning,
            strings::WELCOME_NO_PROVIDER_TITLE,
            strings::WELCOME_NO_PROVIDER_BODY,
        )
    } else if !has_model {
        (
            CalloutTone::Info,
            strings::WELCOME_NO_MODEL_TITLE,
            strings::WELCOME_NO_MODEL_BODY,
        )
    } else {
        return Vec::new();
    };
    let (title, body) = (t!(title_key).to_string(), t!(body_key).to_string());
    render_callout(
        &Callout {
            tone,
            title: Some(&title),
            body: &body,
        },
        card_width,
        theme,
    )
}

fn register_card_hits(
    area: Rect,
    card_rect: Rect,
    card_width: usize,
    inner_width: usize,
    card: &WelcomeCardLayout,
    hit_map: &mut HitMap,
) {
    let (content_x, content_y) = (card_rect.x.saturating_add(2), card_rect.y.saturating_add(1));
    hit_map.push_selection_region(
        Rect::new(
            card_rect.x.saturating_add(1),
            content_y,
            card_width.saturating_sub(2).min(u16::MAX as usize) as u16,
            card_rect.height.saturating_sub(2),
        )
        .intersection(area),
    );
    let quick_y = content_y.saturating_add(card.quick_start_offset as u16);
    if card.two_columns {
        let rows_h = card.quick_rows.len().min(u16::MAX as usize) as u16;
        let right_x = content_x
            .saturating_add(card.item_width.saturating_add(3).min(u16::MAX as usize) as u16);
        let left_w = card.item_width.min(u16::MAX as usize) as u16;
        let right_w = inner_width
            .saturating_sub(card.item_width + 3)
            .min(u16::MAX as usize) as u16;
        hit_map.push_selection_region(
            Rect::new(content_x, quick_y, left_w, rows_h).intersection(area),
        );
        hit_map
            .push_selection_region(Rect::new(right_x, quick_y, right_w, rows_h).intersection(area));
    }
    for (row_index, row) in card.quick_rows.iter().enumerate() {
        let y = quick_y.saturating_add(row_index as u16);
        if y < card_rect.bottom().saturating_sub(1) && y < area.bottom() {
            for &(col, hit_width, command) in &row.hits {
                hit_map.push_target(
                    Rect::new(
                        content_x.saturating_add(col as u16),
                        y,
                        hit_width.min(inner_width.saturating_sub(col)) as u16,
                        1,
                    ),
                    HitTarget::WelcomeCommand(command),
                );
            }
        }
    }
}

fn quick_rows(width: usize, theme: &Theme) -> (Vec<QuickRow>, usize, bool) {
    let key_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(theme.text_muted);
    let command_width = QUICK_COMMANDS
        .iter()
        .map(|(c, _)| display_width(c))
        .max()
        .unwrap_or(8)
        + 2;
    let descriptions: Vec<String> = QUICK_COMMANDS
        .iter()
        .map(|(_, key)| t!(*key).to_string())
        .collect();
    let item_width = command_width
        + descriptions
            .iter()
            .map(|d| display_width(d))
            .max()
            .unwrap_or(8)
        + 2;
    let two_columns = width >= item_width * 2 + 3;
    let split = if two_columns {
        QUICK_COMMANDS.len().div_ceil(2)
    } else {
        QUICK_COMMANDS.len()
    };
    let rows = (0..split)
        .map(|row_index| {
            let mut spans = Vec::new();
            let mut hits = Vec::new();
            let right = two_columns
                .then_some(split + row_index)
                .filter(|&i| i < QUICK_COMMANDS.len());
            let mut col = 0usize;
            for (column, index) in std::iter::once(row_index).chain(right).enumerate() {
                if column == 1 {
                    let padding = item_width + 3 - col;
                    spans.push(Span::raw(" ".repeat(padding)));
                    col += padding;
                }
                let (Some(&(command, _)), Some(description)) =
                    (QUICK_COMMANDS.get(index), descriptions.get(index))
                else {
                    continue;
                };
                let cmd_w = display_width(command);
                let pad = command_width.saturating_sub(cmd_w);
                spans.push(Span::styled((*command).to_owned(), key_style));
                spans.push(Span::raw(" ".repeat(pad)));
                hits.push((col, cmd_w, command));
                col += cmd_w + pad;
                let remaining = if two_columns && column == 0 {
                    item_width.saturating_sub(command_width)
                } else {
                    width.saturating_sub(col)
                };
                let fitted = truncate_ellipsis(description, remaining.max(1));
                col += display_width(&fitted);
                spans.push(Span::styled(fitted, desc_style));
            }
            QuickRow {
                line: Line::from(spans),
                hits,
            }
        })
        .collect();
    (rows, item_width, two_columns)
}
