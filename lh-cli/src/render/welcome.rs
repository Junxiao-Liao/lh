use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::state::AppState,
    theme::Theme,
    transcript::display_width,
    ui::{Callout, CalloutTone, HitMap, HitTarget, render_callout, truncate_ellipsis},
};

const QUICK_COMMANDS: &[(&str, &str)] = &[
    ("/model", "switch model"),
    ("/config", "settings"),
    ("/setup", "guided setup"),
    ("/tree", "rewind or branch"),
    ("/resume", "earlier sessions"),
    ("@file", "attach a file"),
    ("?", "keys"),
];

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
                format!(" {}", env!("CARGO_PKG_VERSION")),
                Style::default().fg(theme.text_faint),
            ),
        ]),
        status_summary_line(state, model, has_model, has_providers, width, theme),
        Line::default(),
        Line::from(Span::styled(
            " Ask anything, or start with",
            Style::default().fg(theme.text_muted),
        )),
    ];

    lines.extend(command_grid(width, theme));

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

    register_quick_command_hits(area, width, hit_map);
    frame.render_widget(Paragraph::new(lines), area);
}

fn register_quick_command_hits(area: Rect, width: usize, hit_map: &mut HitMap) {
    let first_row = area.y.saturating_add(5);
    if width < 58 {
        for (index, (command, _)) in QUICK_COMMANDS.iter().enumerate() {
            hit_map.push_target(
                Rect::new(
                    area.x.saturating_add(3),
                    first_row.saturating_add(index as u16),
                    display_width(command) as u16,
                    1,
                ),
                HitTarget::WelcomeCommand(command),
            );
        }
        return;
    }
    let split = QUICK_COMMANDS.len().div_ceil(2);
    for (row, (command, description)) in QUICK_COMMANDS[..split].iter().enumerate() {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(3),
                first_row.saturating_add(row as u16),
                display_width(command) as u16,
                1,
            ),
            HitTarget::WelcomeCommand(command),
        );
        if let Some((right_command, _)) = QUICK_COMMANDS[split..].get(row).copied() {
            let left_pad = 22usize.saturating_sub(display_width(description)).max(3);
            let right_col = 3 + 10 + display_width(description) + left_pad;
            hit_map.push_target(
                Rect::new(
                    area.x.saturating_add(right_col as u16),
                    first_row.saturating_add(row as u16),
                    display_width(right_command) as u16,
                    1,
                ),
                HitTarget::WelcomeCommand(right_command),
            );
        }
    }
}

fn status_summary_line(
    state: &AppState,
    model: &str,
    has_model: bool,
    has_providers: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let sep = Style::default().fg(theme.text_faint);
    #[cfg(feature = "bundled")]
    let (sandbox_text, sandbox_style) = ("sandbox:on", Style::default().fg(theme.success));
    #[cfg(not(feature = "bundled"))]
    let (sandbox_text, sandbox_style) = ("host (slim)", Style::default().fg(theme.text_muted));

    let model_text = if has_model {
        model.split_once('/').map_or(model, |(_, rest)| rest)
    } else {
        "no model"
    };
    let model_style = if has_model {
        Style::default().fg(theme.text)
    } else {
        Style::default().fg(theme.warning)
    };

    let providers_text = if has_providers {
        state
            .providers
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "no providers".to_owned()
    };
    let providers_style = if has_providers {
        Style::default().fg(theme.text_muted)
    } else {
        Style::default().fg(theme.warning)
    };

    let parts: Vec<(String, Style)> = vec![
        (
            state.workspace_name.clone(),
            Style::default().fg(theme.text_strong),
        ),
        (sandbox_text.to_owned(), sandbox_style),
        (model_text.to_owned(), model_style),
        (providers_text, providers_style),
    ];

    let mut spans = vec![Span::raw(" ")];
    let mut used = 1usize;
    let limit = width.saturating_sub(1).max(1);
    for (index, (text, style)) in parts.into_iter().enumerate() {
        if index > 0 {
            if used + 3 > limit {
                break;
            }
            spans.push(Span::styled(" · ", sep));
            used += 3;
        }
        let remaining = limit.saturating_sub(used);
        if remaining == 0 {
            break;
        }
        let fitted = truncate_ellipsis(&text, remaining);
        used += display_width(&fitted);
        spans.push(Span::styled(fitted, style));
    }
    Line::from(spans)
}

fn command_grid(width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let key_style = Style::default().fg(theme.accent);
    let desc_style = Style::default().fg(theme.text_muted);

    if width < 58 {
        return QUICK_COMMANDS
            .iter()
            .map(|(cmd, desc)| {
                let pad = 10usize.saturating_sub(display_width(cmd));
                Line::from(vec![
                    Span::raw("   "),
                    Span::styled((*cmd).to_owned(), key_style),
                    Span::raw(" ".repeat(pad)),
                    Span::styled((*desc).to_owned(), desc_style),
                ])
            })
            .collect();
    }

    let split = QUICK_COMMANDS.len().div_ceil(2);
    let left = &QUICK_COMMANDS[..split];
    let right = &QUICK_COMMANDS[split..];
    let mut lines = Vec::with_capacity(split);

    for (row, &(l_cmd, l_desc)) in left.iter().enumerate() {
        let mut spans = Vec::new();
        let l_cmd_pad = 10usize.saturating_sub(display_width(l_cmd));
        spans.push(Span::raw("   "));
        spans.push(Span::styled(l_cmd.to_owned(), key_style));
        spans.push(Span::raw(" ".repeat(l_cmd_pad)));
        spans.push(Span::styled(l_desc.to_owned(), desc_style));

        if let Some((r_cmd, r_desc)) = right.get(row).copied() {
            let l_desc_pad = 22usize.saturating_sub(display_width(l_desc)).max(3);
            let r_cmd_pad = 10usize.saturating_sub(display_width(r_cmd));
            spans.push(Span::raw(" ".repeat(l_desc_pad)));
            spans.push(Span::styled(r_cmd.to_owned(), key_style));
            spans.push(Span::raw(" ".repeat(r_cmd_pad)));
            spans.push(Span::styled(r_desc.to_owned(), desc_style));
        }

        lines.push(Line::from(spans));
    }
    lines
}
