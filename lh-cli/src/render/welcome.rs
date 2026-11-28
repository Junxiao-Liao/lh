use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::state::AppState;

pub fn draw_welcome(frame: &mut Frame, state: &AppState, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let theme = &state.theme;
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
                "  lh",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  ·  {}", state.workspace_name),
                Style::default().fg(theme.text_muted),
            ),
        ]),
        Line::default(),
    ];

    let model_style = if has_model {
        Style::default().fg(theme.text_strong)
    } else {
        Style::default().fg(theme.warning)
    };
    lines.push(Line::from(vec![
        Span::styled("  model      ", Style::default().fg(theme.text_faint)),
        Span::styled(model.to_owned(), model_style),
    ]));

    let provider_list = if has_providers {
        state
            .providers
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "none installed".to_owned()
    };
    lines.push(Line::from(vec![
        Span::styled("  providers  ", Style::default().fg(theme.text_faint)),
        Span::styled(
            provider_list,
            Style::default().fg(if has_providers {
                theme.text_muted
            } else {
                theme.warning
            }),
        ),
    ]));

    #[cfg(feature = "bundled")]
    lines.push(Line::from(vec![
        Span::styled("  sandbox    ", Style::default().fg(theme.text_faint)),
        Span::styled("microVM enabled", Style::default().fg(theme.success)),
    ]));
    #[cfg(not(feature = "bundled"))]
    lines.push(Line::from(vec![
        Span::styled("  sandbox    ", Style::default().fg(theme.text_faint)),
        Span::styled("host (slim build)", Style::default().fg(theme.text_muted)),
    ]));

    lines.push(Line::default());

    if !has_providers {
        lines.push(Line::from(Span::styled(
            "  No provider extensions are installed yet.",
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            "  Run `lh install official` to install OpenRouter, OpenAI, Anthropic, Gemini & web tools, or add a custom extension.",
            Style::default().fg(theme.text_muted),
        )));
    } else if !has_model {
        lines.push(Line::from(vec![
            Span::styled("  Get started: ", Style::default().fg(theme.text_strong).add_modifier(Modifier::BOLD)),
            Span::styled("/login", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(" to connect a provider, then ", Style::default().fg(theme.text_muted)),
            Span::styled("/model", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(" to search and pick a model.", Style::default().fg(theme.text_muted)),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::styled("  Ready. ", Style::default().fg(theme.success).add_modifier(Modifier::BOLD)),
            Span::styled(
                "Type a prompt below, `/` for commands, or `@` to reference files.",
                Style::default().fg(theme.text_muted),
            ),
        ]));
    }

    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        "  enter send · shift+enter newline · shift+tab mode · ctrl+o full/brief · ctrl+s copy mode · /help",
        Style::default().fg(theme.text_faint),
    )));

    frame.render_widget(Paragraph::new(lines), area);
}
