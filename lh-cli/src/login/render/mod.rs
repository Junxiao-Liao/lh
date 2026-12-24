mod provider_select;
mod stages;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use self::{
    provider_select::{ProviderSelectSpec, draw_provider_select},
    stages::{draw_credential, draw_custom_provider, draw_subscription},
};
use crate::{
    login::{
        flow::{LoginFlow, LoginStage},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, KeyHint, OverlayInputMetrics, ScreenFrame, ScreenRenderMetrics,
        register_action_bar_keys, render_action_bar_with_hits, render_screen_with_metrics_hits,
    },
};

pub struct LoginOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub(super) fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn hint_text(key: &str) -> String {
    tr(key)
}

pub struct LoginDrawSpec<'a> {
    pub flow: &'a LoginFlow,
    pub tick: usize,
    pub dragging: bool,
}

pub fn draw_login_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &LoginDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> LoginOverlayRender {
    let LoginDrawSpec {
        flow,
        tick,
        dragging,
    } = *spec;
    let width = area.width as usize;
    let hint_pairs = hint_pairs(flow);
    let hints: Vec<KeyHint<'_>> = hint_pairs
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
            &ProviderSelectSpec {
                area: body,
                flow,
                selection,
                choices,
                filter_editor,
                theme,
                dragging,
            },
            hit_map,
        ),
        LoginStage::EnterCredential {
            provider_id,
            editor,
        } => draw_credential(
            frame,
            body,
            &stages::CredentialDrawSpec {
                flow,
                provider_id,
                editor,
                theme,
            },
            hit_map,
        ),
        LoginStage::Subscription { url, .. } => {
            draw_subscription(
                frame,
                body,
                &stages::SubscriptionDrawSpec {
                    flow,
                    url,
                    tick,
                    theme,
                },
                hit_map,
            );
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
        LoginStage::SelectProvider { .. } => None,
    };
    provider.map_or_default(|provider| {
        vec![Span::styled(
            format!(" {provider} "),
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD),
        )]
    })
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
