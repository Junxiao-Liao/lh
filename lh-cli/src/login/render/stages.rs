use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::tr;
use crate::{
    composer::Editor,
    login::{CustomProviderForm, flow::LoginFlow, strings},
    theme::Theme,
    transcript::wrap_line,
    ui::{
        HitMap, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, draw_inline_field,
        glyphs, render_form_dialog, render_section_box,
    },
};

pub(super) struct CredentialDrawSpec<'a> {
    pub(super) flow: &'a LoginFlow,
    pub(super) provider_id: &'a str,
    pub(super) editor: &'a Editor,
    pub(super) theme: &'a Theme,
}

pub(super) fn draw_credential(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &CredentialDrawSpec<'_>,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let CredentialDrawSpec {
        flow,
        provider_id,
        editor,
        theme,
    } = *spec;
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let title = tr(strings::KEY_TITLE);
    let placeholder = t!(strings::KEY_PLACEHOLDER, provider = provider_id).to_string();
    let input = draw_inline_field(
        frame,
        InlineFieldSpec {
            area: Rect::new(area.x, area.y, area.width, input_height),
            title: &title,
            prefix: glyphs::FOCUS_GUTTER,
            placeholder: Some(placeholder.as_str()),
            editor,
            masked: true,
        },
        theme,
        hit_map,
    );
    draw_flow_message(frame, area, flow, input_height, theme);
    input
}

pub(super) struct SubscriptionDrawSpec<'a> {
    pub(super) flow: &'a LoginFlow,
    pub(super) url: &'a str,
    pub(super) tick: usize,
    pub(super) theme: &'a Theme,
}

pub(super) fn draw_subscription(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &SubscriptionDrawSpec<'_>,
    hit_map: &mut HitMap,
) {
    let SubscriptionDrawSpec {
        flow,
        url,
        tick,
        theme,
    } = *spec;
    let message_height = if flow.message.is_some() && area.height >= 7 {
        3
    } else {
        0
    };
    let panel_height = area.height.saturating_sub(message_height);
    if panel_height >= 3 && area.width >= 4 {
        let (inner, _) = render_section_box(
            frame,
            Rect::new(area.x, area.y, area.width, panel_height),
            &PanelSpec {
                title: Some(&tr(strings::STEP_SUBSCRIPTION)),
                badge: None,
                focused: true,
                tone: PanelTone::Accent,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        );
        hit_map.push_selection_region(inner);
        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            tr(strings::SUBSCRIPTION_URL),
            Style::default().fg(theme.text_muted),
        )));
        lines.push(Line::default());
        for part in wrap_line(url, inner.width as usize) {
            lines.push(Line::from(Span::styled(
                part,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::UNDERLINED),
            )));
        }
        lines.push(Line::default());
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
            .get(tick % 10)
            .copied()
            .unwrap_or("⠋");
        lines.push(Line::from(Span::styled(
            format!("{spinner} {}", tr(strings::SUBSCRIPTION_WAITING)),
            Style::default().fg(theme.text_muted),
        )));
        frame.render_widget(Paragraph::new(lines), inner);
    }
    if message_height > 0 {
        draw_flow_message(frame, area, flow, panel_height, theme);
    }
}

pub(super) fn draw_custom_provider(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &LoginFlow,
    form: &CustomProviderForm,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    render_form_dialog(frame, area, &form.dialog, theme, hit_map);
    if let Some(message) = &flow.message {
        let y = area.bottom().saturating_sub(2);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                message.clone(),
                Style::default().fg(if flow.message_is_error {
                    theme.error
                } else {
                    theme.success
                }),
            ))),
            Rect::new(area.x + 2, y, area.width.saturating_sub(4), 1),
        );
    }
    None
}

pub(super) fn draw_notice_box(
    frame: &mut Frame<'_>,
    area: Rect,
    message: &str,
    is_error: bool,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let tone = if is_error {
        PanelTone::Warning
    } else {
        PanelTone::Success
    };
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(if is_error {
                strings::WARNING_TITLE
            } else {
                strings::NOTE_TITLE
            })),
            badge: None,
            focused: false,
            tone,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    render_text_lines(
        frame,
        inner,
        message,
        if is_error {
            theme.warning
        } else {
            theme.success
        },
    );
}

fn draw_flow_message(frame: &mut Frame<'_>, area: Rect, flow: &LoginFlow, top: u16, theme: &Theme) {
    let Some(message) = &flow.message else {
        return;
    };
    if area.height <= top {
        return;
    }
    let color = if flow.message_is_error {
        theme.error
    } else {
        theme.success
    };
    let rect = Rect::new(
        area.x,
        area.y.saturating_add(top),
        area.width,
        area.height - top,
    );
    render_text_lines(frame, rect, message, color);
}

pub(super) fn render_text_lines(
    frame: &mut Frame<'_>,
    area: Rect,
    text: &str,
    color: ratatui::style::Color,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = wrap_line(text, area.width as usize)
        .into_iter()
        .take(area.height as usize)
        .map(|line| Line::from(Span::styled(line, Style::default().fg(color))))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), area);
}
