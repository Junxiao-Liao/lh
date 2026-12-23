use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    flow::{LoginFlow, LoginStage, add_custom_provider_row},
    strings,
};
use crate::{
    composer::Editor,
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{LineWindow, ViewportHit, draw_line_window},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, draw_inline_field, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_form_dialog,
        render_screen_with_metrics_hits, render_section_box, truncate_ellipsis,
    },
};

pub struct LoginOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn hint_text(key: &str) -> String {
    tr(key)
}

pub fn draw_login_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &LoginFlow,
    tick: usize,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> LoginOverlayRender {
    let width = area.width as usize;
    let hint_pairs = hint_pairs(flow);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let title_key = if flow.logout {
        strings::LOGOUT_TITLE
    } else {
        strings::TITLE
    };
    let step = login_step_label(flow);
    let right_chips = login_right_chips(flow, theme);
    let title = tr(title_key);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[title.as_str(), step.as_str()],
            right_chips,
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    let body = metrics.body_area;
    if body.width == 0 || body.height == 0 {
        return LoginOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    let input = match &flow.stage {
        LoginStage::SelectProvider {
            selection,
            choices,
            filter_editor,
        } => draw_provider_select(
            frame,
            body,
            flow,
            selection,
            choices,
            filter_editor,
            theme,
            hit_map,
            dragging,
        ),
        LoginStage::EnterCredential {
            provider_id,
            editor,
        } => draw_credential(frame, body, flow, provider_id, editor, theme, hit_map),
        LoginStage::Subscription { url, .. } => {
            draw_subscription(frame, body, flow, url, tick, theme, hit_map);
            None
        }
        LoginStage::CustomProvider(form) => {
            draw_custom_provider(frame, body, flow, form, theme, hit_map)
        }
    };
    LoginOverlayRender {
        input,
        screen: metrics,
    }
}

fn login_step_label(flow: &LoginFlow) -> String {
    match &flow.stage {
        LoginStage::SelectProvider { .. } => tr(strings::STEP_PROVIDER),
        LoginStage::EnterCredential { .. } => tr(strings::STEP_CREDENTIAL),
        LoginStage::Subscription { .. } => tr(strings::STEP_SUBSCRIPTION),
        LoginStage::CustomProvider(_) => tr(strings::STEP_CUSTOM_FORM),
    }
}

fn login_right_chips(flow: &LoginFlow, theme: &Theme) -> Vec<Span<'static>> {
    let provider = match &flow.stage {
        LoginStage::EnterCredential { provider_id, .. } => Some(provider_id.clone()),
        LoginStage::Subscription { provider_id, .. } => Some(provider_id.clone()),
        LoginStage::CustomProvider(form) => {
            let values = form.dialog.values();
            let id = values.text("id").unwrap_or_default().trim();
            (!id.is_empty()).then(|| id.to_owned())
        }
        _ => None,
    };
    provider
        .map(|provider| {
            vec![Span::styled(
                format!(" {provider} "),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )]
        })
        .unwrap_or_default()
}

fn hint_pairs(flow: &LoginFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        LoginStage::SelectProvider { selection, .. } => {
            let mut hints = vec![("↑↓", hint_text(strings::HINT_CHOOSE))];
            if !selection.is_empty() {
                hints.push((
                    "enter",
                    hint_text(if flow.logout {
                        strings::HINT_REMOVE
                    } else {
                        strings::HINT_SELECT
                    }),
                ));
            }
            hints.push(("esc", hint_text(strings::HINT_CLOSE)));
            hints
        }
        LoginStage::EnterCredential { .. } => vec![
            ("enter", hint_text(strings::HINT_SAVE)),
            ("esc", hint_text(strings::HINT_BACK)),
        ],
        LoginStage::Subscription { .. } => vec![("esc", hint_text(strings::HINT_BACK))],
        LoginStage::CustomProvider(_) => vec![
            ("↑↓", hint_text(strings::HINT_FIELDS)),
            ("enter", hint_text(strings::HINT_CREATE)),
            ("esc", hint_text(strings::HINT_BACK)),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_provider_select(
    frame: &mut Frame,
    area: Rect,
    flow: &LoginFlow,
    selection: &crate::selection::Selection,
    choices: &[super::ProviderChoice],
    filter_editor: &Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> Option<OverlayInputMetrics> {
    let search_height = if area.height >= 4 { 3 } else { 1 };
    let input = draw_inline_field(
        frame,
        Rect::new(area.x, area.y, area.width, search_height),
        &tr(strings::SEARCH_TITLE),
        glyphs::FOCUS_GUTTER,
        Some(&tr(strings::SEARCH_PLACEHOLDER)),
        filter_editor,
        false,
        theme,
        hit_map,
    );
    let notice_height = flow
        .message
        .as_ref()
        .filter(|_| area.height.saturating_sub(search_height) >= 7)
        .map(|message| {
            (wrap_line(message, area.width.saturating_sub(4) as usize).len() + 2)
                .min(5)
                .min(area.height.saturating_sub(search_height + 3) as usize) as u16
        })
        .unwrap_or(0);
    if notice_height > 0
        && let Some(message) = &flow.message
    {
        draw_notice_box(
            frame,
            Rect::new(
                area.x,
                area.y.saturating_add(search_height),
                area.width,
                notice_height,
            ),
            message,
            flow.message_is_error,
            theme,
            hit_map,
        );
    }
    let detail_lines: Vec<String> = if area.height.saturating_sub(search_height + notice_height) >= 6
    {
        selection
            .selected_index()
            .and_then(|choice_index| {
                if let Some(choice) = choices.get(choice_index) {
                    let configured = if choice.configured {
                        format!("  {}", tr(strings::CONFIGURED))
                    } else {
                        String::new()
                    };
                    Some(format!("{}  {}{configured}", choice.id, choice.method))
                } else if !flow.logout && choice_index == choices.len() {
                    Some(add_custom_provider_row())
                } else {
                    None
                }
            })
            .map(|text| {
                wrap_line(&text, area.width.max(1) as usize)
                    .into_iter()
                    .take(2)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let detail_height = detail_lines.len() as u16;
    let list_y = area.y.saturating_add(search_height + notice_height);
    let list_height = area
        .height
        .saturating_sub(search_height + notice_height + detail_height);
    if list_height < 3 || area.width < 12 {
        return input;
    }
    let list_area = Rect::new(area.x, list_y, area.width, list_height);
    let (inner, _) = render_section_box(
        frame,
        list_area,
        &PanelSpec {
            title: Some(&tr(strings::PROVIDERS_TITLE)),
            badge: None,
            focused: false,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return input;
    }
    if selection.is_empty() {
        render_text_lines(frame, inner, &tr(strings::EMPTY_FILTERED), theme.text_muted);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return input;
    }
    let width = inner.width as usize;
    let visible = selection.visible();
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (choice_index, _)) in visible.iter().enumerate() {
        lines.push(provider_line(
            *choice_index,
            choices,
            flow.logout,
            position == selection.selected_position(),
            width,
            theme,
        ));
        hits.push(ViewportHit {
            line: position,
            start_col: 0,
            end_col: width,
            target: HitTarget::LoginRow(position),
        });
    }
    let mut window = LineWindow::new(lines);
    window.hits = hits;
    window.follow_line = flow
        .scroll_offset
        .is_none()
        .then_some(selection.selected_position());
    draw_line_window(
        frame,
        inner,
        &window,
        flow.scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
    );
    if detail_height > 0 {
        let rendered_detail: Vec<Line<'static>> = detail_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        frame.render_widget(
            Paragraph::new(rendered_detail),
            Rect::new(
                area.x,
                list_y.saturating_add(list_height),
                area.width,
                detail_height,
            ),
        );
    }
    input
}

fn provider_line(
    choice_index: usize,
    choices: &[super::ProviderChoice],
    logout: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    let mut spans = Vec::new();
    spans.push(Span::styled(
        gutter,
        if focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        },
    ));
    if let Some(choice) = choices.get(choice_index) {
        let configured = if choice.configured {
            format!(" {} ", tr(strings::CONFIGURED))
        } else {
            String::new()
        };
        let fixed =
            display_width(gutter) + display_width(&choice.method) + display_width(&configured) + 3;
        spans.push(Span::styled(
            truncate_ellipsis(&choice.id, width.saturating_sub(fixed).max(1)),
            Style::default()
                .fg(if focused {
                    theme.text_strong
                } else {
                    theme.accent
                })
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            choice.method.clone(),
            Style::default().fg(theme.text_muted),
        ));
        if choice.configured {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                configured,
                Style::default().fg(theme.success).bg(theme.surface),
            ));
        }
    } else if !logout && choice_index == choices.len() {
        spans.push(Span::styled(
            truncate_ellipsis(&add_custom_provider_row(), width.saturating_sub(2).max(1)),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if focused {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
        let used: usize = spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        if used < width {
            spans.push(Span::styled(
                " ".repeat(width - used),
                Style::default().bg(theme.row_focus_bg),
            ));
        }
    }
    Line::from(spans)
}

fn draw_credential(
    frame: &mut Frame,
    area: Rect,
    flow: &LoginFlow,
    provider_id: &str,
    editor: &Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let placeholder = t!(strings::KEY_PLACEHOLDER, provider = provider_id).to_string();
    let input = draw_inline_field(
        frame,
        Rect::new(area.x, area.y, area.width, input_height),
        &tr(strings::KEY_TITLE),
        glyphs::FOCUS_GUTTER,
        Some(placeholder.as_str()),
        editor,
        true,
        theme,
        hit_map,
    );
    draw_flow_message(frame, area, flow, input_height, theme);
    input
}

fn draw_subscription(
    frame: &mut Frame,
    area: Rect,
    flow: &LoginFlow,
    url: &str,
    tick: usize,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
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
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"][tick % 10];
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

fn draw_custom_provider(
    frame: &mut Frame,
    area: Rect,
    flow: &LoginFlow,
    form: &super::CustomProviderForm,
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

fn draw_notice_box(
    frame: &mut Frame,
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

fn draw_flow_message(frame: &mut Frame, area: Rect, flow: &LoginFlow, top: u16, theme: &Theme) {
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

fn render_text_lines(frame: &mut Frame, area: Rect, text: &str, color: ratatui::style::Color) {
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
