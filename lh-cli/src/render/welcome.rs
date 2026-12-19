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
        Callout, CalloutTone, HitMap, HitTarget, PanelTone, box_lines, render_callout,
        truncate_ellipsis,
    },
};

const QUICK_COMMANDS: &[(&str, &str)] = &[
    ("/model", "welcome.command_model"),
    ("/config", "welcome.command_config"),
    ("/setup", "welcome.command_setup"),
    ("/skills", "welcome.command_skills"),
    ("/tree", "welcome.command_tree"),
    ("/resume", "welcome.command_resume"),
    ("?", "welcome.command_keys"),
];

struct QuickRow {
    line: Line<'static>,
    hits: Vec<(usize, usize, &'static str)>,
}

pub fn draw_welcome(frame: &mut Frame, state: &AppState, area: Rect, hit_map: &mut HitMap) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let theme = &state.theme;
    let width = area.width as usize;
    let model = state
        .active_session()
        .map(|session| session.model.as_str())
        .unwrap_or("no model");
    let has_model = model != "no model" && !model.is_empty();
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
    let rows = quick_rows(panel_width.saturating_sub(4).max(1), theme);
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
    lines.extend(boxed);
    let quick_rows_len = rows.len();
    for (row_index, row) in rows.into_iter().enumerate() {
        let y = area.y.saturating_add((panel_start + 1 + row_index) as u16);
        if row_index < quick_rows_len && y < area.y + area.height {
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

    if !has_providers {
        lines.push(Line::default());
        lines.extend(render_callout(
            &Callout {
                tone: CalloutTone::Warning,
                title: Some("No provider configured"),
                body: "Run /setup or /connect to configure a provider, or `lh install official` to install official extensions.",
            },
            width,
            theme,
        ));
    } else if !has_model {
        lines.push(Line::default());
        lines.extend(render_callout(
            &Callout {
                tone: CalloutTone::Info,
                title: Some("No model selected"),
                body: "Run /connect to sign in, /model to choose a model, or /setup for guided setup.",
            },
            width,
            theme,
        ));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn quick_rows(width: usize, theme: &Theme) -> Vec<QuickRow> {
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
            let (command, _) = QUICK_COMMANDS[index];
            let description = &descriptions[index];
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
    rows
}
