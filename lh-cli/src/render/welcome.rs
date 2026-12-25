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
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, HitMap, HitTarget, PanelTone, box_lines, glyphs::spinner,
        render_callout, truncate_ellipsis,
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

struct QuickRow {
    line: Line<'static>,
    hits: Vec<(usize, usize, &'static str)>,
}

pub(super) fn draw_opening(frame: &mut Frame<'_>, state: &AppState, area: Rect) {
    let line = Line::styled(spinner(state.tick), Style::default().fg(state.theme.accent));
    frame.render_widget(Paragraph::new(line), area);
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
    let width = area.width as usize;
    let no_model = rust_i18n::t!("app.no_model").to_string();
    let model = state
        .active_session()
        .map_or(no_model.as_str(), |session| session.model.as_str());
    let has_model = model != rust_i18n::t!("app.no_model").as_ref() && !model.is_empty();
    let has_providers = !state.providers.is_empty();

    let mut lines: Vec<Line<'static>> = vec![
        Line::default(),
        Line::from(vec![
            Span::styled(
                " lh",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {}", crate::update::current_version()),
                Style::default().fg(theme.text_faint),
            ),
        ]),
        Line::default(),
        Line::from(Span::styled(
            format!(" {}", t!("welcome.ask_anything")),
            Style::default().fg(theme.text_muted),
        )),
        Line::default(),
    ];

    let panel_width = width.clamp(20, 76);
    push_quick_start_panel(&mut lines, area, panel_width, theme, hit_map);
    if !has_providers {
        push_welcome_callout(
            &mut lines,
            area,
            &WelcomeCalloutSpec {
                tone: CalloutTone::Warning,
                title_key: crate::strings::WELCOME_NO_PROVIDER_TITLE,
                body_key: crate::strings::WELCOME_NO_PROVIDER_BODY,
            },
            theme,
            hit_map,
        );
    } else if !has_model {
        push_welcome_callout(
            &mut lines,
            area,
            &WelcomeCalloutSpec {
                tone: CalloutTone::Info,
                title_key: crate::strings::WELCOME_NO_MODEL_TITLE,
                body_key: crate::strings::WELCOME_NO_MODEL_BODY,
            },
            theme,
            hit_map,
        );
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn push_quick_start_panel(
    lines: &mut Vec<Line<'static>>,
    area: Rect,
    panel_width: usize,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let (rows, item_width, two_columns) = quick_rows(panel_width.saturating_sub(4).max(1), theme);
    let panel_start = lines.len();
    let boxed = box_lines(
        Some(t!("welcome.quick_start").as_ref()),
        None,
        rows.iter().map(|row| row.line.clone()).collect(),
        panel_width,
        false,
        PanelTone::Default,
        theme,
    );
    let boxed_height = boxed.len();
    lines.extend(boxed);
    hit_map.push_selection_region(
        Rect::new(
            area.x.saturating_add(1),
            area.y.saturating_add((panel_start + 1) as u16),
            panel_width.saturating_sub(2).min(u16::MAX as usize) as u16,
            boxed_height.saturating_sub(2).min(u16::MAX as usize) as u16,
        )
        .intersection(area),
    );
    if two_columns {
        let rows_height = rows.len().min(u16::MAX as usize) as u16;
        let left_width = item_width.min(u16::MAX as usize) as u16;
        let right_start = item_width.saturating_add(3).min(u16::MAX as usize) as u16;
        let content_x = area.x.saturating_add(2);
        let content_y = area.y.saturating_add((panel_start + 1) as u16);
        hit_map.push_selection_region(
            Rect::new(content_x, content_y, left_width, rows_height).intersection(area),
        );
        hit_map.push_selection_region(
            Rect::new(
                content_x.saturating_add(right_start),
                content_y,
                panel_width
                    .saturating_sub(4)
                    .saturating_sub(item_width + 3)
                    .min(u16::MAX as usize) as u16,
                rows_height,
            )
            .intersection(area),
        );
    }
    for (row_index, row) in rows.into_iter().enumerate() {
        let y = area.y.saturating_add((panel_start + 1 + row_index) as u16);
        if y < area.y + area.height {
            for (col, hit_width, command) in row.hits {
                hit_map.push_target(
                    Rect::new(
                        area.x.saturating_add((col + 2) as u16),
                        y,
                        hit_width.min(panel_width.saturating_sub(col + 2)) as u16,
                        1,
                    ),
                    HitTarget::WelcomeCommand(command),
                );
            }
        }
    }
}

struct WelcomeCalloutSpec {
    tone: CalloutTone,
    title_key: &'static str,
    body_key: &'static str,
}

fn push_welcome_callout(
    lines: &mut Vec<Line<'static>>,
    area: Rect,
    spec: &WelcomeCalloutSpec,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    lines.push(Line::default());
    let callout_y = lines.len();
    let title = rust_i18n::t!(spec.title_key).to_string();
    let body = rust_i18n::t!(spec.body_key).to_string();
    let callout_lines = render_callout(
        &Callout {
            tone: spec.tone,
            title: Some(title.as_str()),
            body: body.as_str(),
        },
        area.width as usize,
        theme,
    );
    let callout_height = callout_lines.len().min(u16::MAX as usize) as u16;
    lines.extend(callout_lines);
    hit_map.push_selection_region(
        Rect::new(
            area.x,
            area.y.saturating_add(callout_y as u16),
            area.width,
            callout_height,
        )
        .intersection(area),
    );
}

fn quick_rows(width: usize, theme: &Theme) -> (Vec<QuickRow>, usize, bool) {
    let key_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(theme.text_muted);
    let command_width = QUICK_COMMANDS
        .iter()
        .map(|(command, _)| display_width(command))
        .max()
        .unwrap_or(8)
        + 2;
    let descriptions: Vec<String> = QUICK_COMMANDS
        .iter()
        .map(|(_, key)| t!(*key).to_string())
        .collect();
    let desc_width = descriptions
        .iter()
        .map(|description| display_width(description))
        .max()
        .unwrap_or(8);
    let item_width = command_width + desc_width + 2;
    let two_columns = width >= item_width * 2 + 3;
    let split = if two_columns {
        QUICK_COMMANDS.len().div_ceil(2)
    } else {
        QUICK_COMMANDS.len()
    };
    let mut rows = Vec::new();
    for row_index in 0..split {
        let mut spans = Vec::new();
        let mut hits = Vec::new();
        let indexes: Vec<usize> = if two_columns {
            let mut values = vec![row_index];
            if let Some(right) =
                (split + row_index < QUICK_COMMANDS.len()).then_some(split + row_index)
            {
                values.push(right);
            }
            values
        } else {
            vec![row_index]
        };
        let mut col = 0usize;
        for (column, index) in indexes.into_iter().enumerate() {
            if column == 1 {
                let padding = item_width + 3 - col;
                spans.push(Span::raw(" ".repeat(padding)));
                col += padding;
            }
            let Some(&(command, _)) = QUICK_COMMANDS.get(index) else {
                continue;
            };
            let Some(description) = descriptions.get(index) else {
                continue;
            };
            spans.push(Span::styled((*command).to_owned(), key_style));
            hits.push((col, display_width(command), command));
            col += display_width(command);
            let padding = command_width.saturating_sub(display_width(command));
            spans.push(Span::raw(" ".repeat(padding)));
            col += padding;
            let remaining = if two_columns && column == 0 {
                item_width.saturating_sub(command_width)
            } else {
                width.saturating_sub(col)
            };
            let fitted = truncate_ellipsis(description, remaining.max(1));
            spans.push(Span::styled(fitted.clone(), desc_style));
            col += display_width(&fitted);
        }
        rows.push(QuickRow {
            line: Line::from(spans),
            hits,
        });
    }
    (rows, item_width, two_columns)
}
