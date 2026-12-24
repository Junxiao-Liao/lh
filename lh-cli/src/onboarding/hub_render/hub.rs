use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    onboarding::{
        catalog::OnboardingStatus,
        steps::{OnboardingFlow, OnboardingStep},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, KvRow, PanelSpec, PanelTone, ScreenFrame, ScreenRenderMetrics,
        StatusBannerTone, display_width, glyphs, register_action_bar_keys,
        render_action_bar_with_hits, render_kv_row, render_screen_with_metrics_hits,
        render_section_box, render_status_banner, tr,
    },
};

pub(super) fn draw_setup_hub(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> (Option<(u16, u16, usize, usize)>, ScreenRenderMetrics) {
    let width = area.width as usize;
    let hint_pairs = hub_hint_pairs(flow);
    let hints = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect::<Vec<_>>();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let base = draw_hub_chrome(frame, area, flow, action_bar.line.clone(), theme, hit_map);
    register_action_bar_keys(area, base.bottom_row_y, &action_bar, &hints, hit_map);
    let body = base.body_area;
    if body.height < 5 {
        return (None, base);
    }

    let has_provider = !status.connected_providers.is_empty();
    let has_model = !status.active_model.is_empty()
        && status.active_model != rust_i18n::t!("app.no_model").as_ref();
    let mut y = draw_hub_banner(
        frame,
        body,
        &HubBannerSpec {
            flow,
            has_provider,
            has_model,
        },
        theme,
        hit_map,
    );
    y = y.saturating_add(1);
    if y >= body.bottom() {
        return (None, base);
    }
    let panel_area = Rect::new(body.x, y, body.width, body.bottom().saturating_sub(y));
    let title = rust_i18n::t!(strings::HUB_TITLE).to_string();
    let (inner, _) = render_section_box(
        frame,
        panel_area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Accent,
            fill_bg: Some(theme.surface_raised),
        },
        true,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.height == 0 {
        return (None, base);
    }
    draw_hub_rows(
        frame,
        &HubRowsSpec {
            inner,
            flow,
            status,
            has_provider,
            has_model,
        },
        theme,
        hit_map,
    );
    (None, base)
}

fn hub_hint_pairs(flow: &OnboardingFlow) -> Vec<(&'static str, String)> {
    if flow.confirm_quit {
        vec![
            ("enter", tr(strings::QUIT_EXIT)),
            ("esc", tr(strings::QUIT_STAY)),
        ]
    } else {
        vec![
            ("tab", tr(strings::HINT_STEPS)),
            ("↑↓", tr(strings::HINT_MOVE)),
            ("enter", tr(strings::HINT_OPEN)),
            ("ctrl+s", tr(strings::HINT_SCOPE)),
            ("esc", tr(strings::HINT_BACK)),
        ]
    }
}

fn draw_hub_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    bottom_line: Line<'static>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let scope_text = match flow.scope {
        lh_core::api::config::WriteScope::Project => {
            rust_i18n::t!("onboarding.scope_project").to_string()
        }
        lh_core::api::config::WriteScope::Global => {
            rust_i18n::t!("onboarding.scope_global").to_string()
        }
    };
    let breadcrumb_setup = rust_i18n::t!("onboarding.breadcrumb_setup").to_string();
    let breadcrumbs = ["lh", breadcrumb_setup.as_str()];
    render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: vec![Span::styled(
                scope_text,
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )],
            body: Vec::new(),
            callout: None,
            bottom_line,
            scroll: 0,
        },
        theme,
        hit_map,
    )
}

pub(super) struct HubBannerSpec<'a> {
    pub(super) flow: &'a OnboardingFlow,
    pub(super) has_provider: bool,
    pub(super) has_model: bool,
}

fn draw_hub_banner(
    frame: &mut Frame<'_>,
    body: Rect,
    spec: &HubBannerSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> u16 {
    let HubBannerSpec {
        flow,
        has_provider,
        has_model,
    } = *spec;
    let mut y = body.y;
    if flow.confirm_quit {
        let text = format!(
            "{} {}",
            rust_i18n::t!(strings::QUIT_TITLE),
            rust_i18n::t!(strings::QUIT_BODY)
        );
        for line in
            render_status_banner(&text, StatusBannerTone::Warning, body.width as usize, theme)
        {
            frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
            y = y.saturating_add(1);
        }
        let stay_text = format!("[ {} ]", tr(strings::QUIT_STAY));
        let exit_text = format!("[ {} ]", tr(strings::QUIT_EXIT));
        let stay_width = display_width(&stay_text).min(u16::MAX as usize) as u16;
        let exit_width = display_width(&exit_text).min(u16::MAX as usize) as u16;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(
                    stay_text,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("  "),
                Span::styled(
                    exit_text,
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
            ])),
            Rect::new(body.x, y, body.width, 1),
        );
        let button_x = body
            .x
            .saturating_add(display_width(glyphs::EMPTY_GUTTER) as u16);
        hit_map.push_target(
            Rect::new(button_x, y, stay_width, 1),
            HitTarget::OnboardingQuitStay,
        );
        hit_map.push_target(
            Rect::new(
                button_x.saturating_add(stay_width).saturating_add(2),
                y,
                exit_width,
                1,
            ),
            HitTarget::OnboardingQuitExit,
        );
        return y.saturating_add(1);
    }
    let (text, tone) = if let Some((message, is_error)) = &flow.status_message {
        let tone = if *is_error {
            StatusBannerTone::Error
        } else {
            StatusBannerTone::Success
        };
        (message.clone(), tone)
    } else if has_provider && has_model {
        (
            rust_i18n::t!(strings::HUB_READY).to_string(),
            StatusBannerTone::Success,
        )
    } else if !has_provider && !has_model {
        (
            rust_i18n::t!(strings::HUB_MISSING_BOTH).to_string(),
            StatusBannerTone::Warning,
        )
    } else if !has_provider {
        (
            rust_i18n::t!(strings::HUB_MISSING_PROVIDER).to_string(),
            StatusBannerTone::Warning,
        )
    } else {
        (
            rust_i18n::t!(strings::HUB_MISSING_MODEL).to_string(),
            StatusBannerTone::Warning,
        )
    };
    for line in render_status_banner(&text, tone, body.width as usize, theme) {
        frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
        y = y.saturating_add(1);
    }
    y
}

struct HubRowsSpec<'a> {
    inner: Rect,
    flow: &'a OnboardingFlow,
    status: &'a OnboardingStatus<'a>,
    has_provider: bool,
    has_model: bool,
}

fn draw_hub_rows(
    frame: &mut Frame<'_>,
    spec: &HubRowsSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let HubRowsSpec {
        inner,
        flow,
        status,
        has_provider,
        has_model,
    } = *spec;
    let details = build_hub_details(status, has_model);
    let not_connected = rust_i18n::t!(strings::PROVIDER_NOT_CONNECTED).to_string();
    let not_selected = rust_i18n::t!(strings::HUB_NOT_SELECTED).to_string();
    for (index, (label, value, meta)) in details.iter().enumerate() {
        if index as u16 >= inner.height {
            break;
        }
        let row = render_kv_row(
            &KvRow {
                label: &format!("{}. {}", index + 1, label),
                value,
                meta,
                inherited: false,
                focused: flow.content_index == index,
                muted_value: index < 2 && (value == &not_connected || value == &not_selected),
                warning: false,
                prefix: None,
            },
            27,
            inner.width as usize,
            theme,
        );
        let row_y = inner.y + index as u16;
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(inner.x, row_y, inner.width, 1),
        );
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::OnboardingRow(index),
        );
    }

    let start_index = 6usize;
    let start_y = inner.y + 7u16.min(inner.height.saturating_sub(1));
    if start_y < inner.bottom() {
        let locked = !(has_provider && has_model);
        let label = format!("[ {} ]", rust_i18n::t!(strings::HUB_START));
        let value = if locked {
            rust_i18n::t!(strings::HUB_START_LOCKED).to_string()
        } else {
            String::new()
        };
        let row = render_kv_row(
            &KvRow {
                label: &label,
                value: &value,
                meta: "",
                inherited: false,
                focused: flow.content_index == start_index,
                muted_value: locked,
                warning: false,
                prefix: None,
            },
            27,
            inner.width as usize,
            theme,
        );
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(inner.x, start_y, inner.width, 1),
        );
        hit_map.push_target(
            Rect::new(inner.x, start_y, inner.width, 1),
            HitTarget::OnboardingRow(start_index),
        );
    }
}

fn build_hub_details(
    status: &OnboardingStatus<'_>,
    has_model: bool,
) -> [(String, String, String); 6] {
    let required = rust_i18n::t!(strings::REQUIRED).to_string();
    let optional = rust_i18n::t!(strings::OPTIONAL).to_string();
    let connected = rust_i18n::t!(strings::PROVIDER_CONNECTED).to_string();
    let not_connected = rust_i18n::t!(strings::PROVIDER_NOT_CONNECTED).to_string();
    let not_selected = rust_i18n::t!(strings::HUB_NOT_SELECTED).to_string();
    let provider_value = status
        .connected_providers
        .first()
        .map_or(not_connected, |provider| {
            format!("{provider} ({connected})")
        });
    let model_value = if has_model {
        status.active_model.to_owned()
    } else {
        not_selected
    };
    let general = if status.subagent_general_enabled {
        rust_i18n::t!("onboarding.on")
    } else {
        rust_i18n::t!("onboarding.off")
    };
    [
        (
            OnboardingStep::Provider.label(),
            provider_value,
            required.clone(),
        ),
        (OnboardingStep::Model.label(), model_value, required),
        (
            OnboardingStep::Permissions.label(),
            status.permission_mode.to_owned(),
            optional.clone(),
        ),
        (
            OnboardingStep::Editing.label(),
            status.edit_mode.to_owned(),
            optional.clone(),
        ),
        (
            OnboardingStep::Subagents.label(),
            rust_i18n::t!("onboarding.hub_subagents_detail", state = general.as_ref()).to_string(),
            optional.clone(),
        ),
        (
            OnboardingStep::Extensions.label(),
            rust_i18n::t!(strings::HUB_EXTENSIONS_DETAIL).to_string(),
            optional,
        ),
    ]
}
