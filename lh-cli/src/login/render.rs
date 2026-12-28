use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    flow::{LoginFlow, LoginStage, ProviderChoice, ProviderConnection},
    strings,
};
use crate::{
    composer::Editor,
    theme::Theme,
    ui::{
        HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PickListSpec, PickRow,
        ScreenWithInput, StatusBannerTone, draw_empty_screen, draw_inline_field, draw_notice,
        draw_pick_list, glyphs, render_form_dialog, split_top, strings::NO_MATCH, tr, wrap_line,
    },
};

const INPUT_HEIGHT: u16 = 3;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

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
) -> ScreenWithInput {
    let flow = spec.flow;
    let title = tr(if flow.logout {
        strings::LOGOUT_TITLE
    } else {
        strings::TITLE
    });
    let custom_provider = tr(strings::STEP_CUSTOM_FORM);
    let second_crumb = match &flow.stage {
        LoginStage::ChooseProvider => None,
        LoginStage::EnterCredential { provider_id, .. }
        | LoginStage::Subscription { provider_id, .. } => Some(provider_id.as_str()),
        LoginStage::CustomProvider(_) => Some(custom_provider.as_str()),
    };
    let breadcrumbs: Vec<&str> = [title.as_str()].into_iter().chain(second_crumb).collect();
    let screen = draw_empty_screen(frame, area, &breadcrumbs, &key_hints(flow), theme, hit_map);
    let body = screen.body_area;
    let input = match &flow.stage {
        LoginStage::ChooseProvider => draw_providers(frame, body, spec, theme, hit_map),
        LoginStage::EnterCredential {
            editor, key_page, ..
        } => {
            let rest = draw_key_page(frame, body, key_page.as_deref(), theme, hit_map);
            draw_credential(frame, rest, flow, editor, theme, hit_map)
        }
        LoginStage::Subscription { url, .. } => {
            let rest = draw_notice(frame, body, notice(flow), theme, hit_map);
            draw_subscription(frame, rest, url, spec.tick, theme);
            hit_map.push_selection_region(rest);
            None
        }
        LoginStage::CustomProvider(form) => {
            let rest = draw_notice(frame, body, notice(flow), theme, hit_map);
            render_form_dialog(frame, rest, &form.dialog, theme, hit_map);
            None
        }
    };
    ScreenWithInput { input, screen }
}

fn notice(flow: &LoginFlow) -> Option<(&str, StatusBannerTone)> {
    flow.notice.as_ref().map(|notice| {
        let tone = if notice.is_error {
            StatusBannerTone::Error
        } else {
            StatusBannerTone::Info
        };
        (notice.text.as_str(), tone)
    })
}

fn draw_providers(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &LoginDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let flow = spec.flow;
    let rows: Vec<PickRow> = flow
        .list
        .selection
        .visible()
        .iter()
        .enumerate()
        .map(|(position, (index, _))| {
            provider_row(flow.providers.get(*index), flow.logout, position, theme)
        })
        .collect();
    draw_pick_list(
        frame,
        area,
        &PickListSpec {
            search: Some(&flow.list.search),
            rows: &rows,
            selected: Some(flow.list.selection.selected_position()),
            empty_text: &tr(if flow.logout && flow.providers.is_empty() {
                strings::NOTHING_TO_LOG_OUT
            } else {
                NO_MATCH
            }),
            notice: notice(flow),
            scroll: flow.list.scroll_offset,
            dragging: spec.dragging,
        },
        theme,
        hit_map,
    )
}

fn provider_row(
    choice: Option<&ProviderChoice>,
    logout: bool,
    position: usize,
    theme: &Theme,
) -> PickRow {
    let target = HitTarget::LoginRow(position);
    let Some(choice) = choice else {
        return PickRow {
            name: tr(strings::ADD_CUSTOM_PROVIDER),
            detail: String::new(),
            detail_color: None,
            about: String::new(),
            target,
        };
    };
    let has_key = matches!(
        choice.connection,
        ProviderConnection::Saved | ProviderConnection::FromEnvironment(_)
    );
    PickRow {
        name: choice.id.clone(),
        detail: if logout {
            String::new()
        } else {
            choice.detail()
        },
        detail_color: has_key.then_some(theme.success),
        about: String::new(),
        target,
    }
}

fn draw_key_page(
    frame: &mut Frame<'_>,
    area: Rect,
    key_page: Option<&str>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Rect {
    let Some(address) = key_page else {
        return area;
    };
    let link = link_style(theme);
    let lines: Vec<_> = wrap_line(address, usize::from(area.width).max(1))
        .into_iter()
        .map(|part| Line::from(Span::styled(part, link)))
        .collect();
    let height = u16::try_from(lines.len() + 1).unwrap_or(u16::MAX);
    let (link_area, rest) = split_top(area, height);
    frame.render_widget(Paragraph::new(lines), link_area);
    hit_map.push_selection_region(link_area);
    rest
}

fn draw_credential(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &LoginFlow,
    editor: &Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let (input_area, rest) = split_top(area, INPUT_HEIGHT);
    draw_notice(frame, rest, notice(flow), theme, hit_map);
    draw_inline_field(
        frame,
        InlineFieldSpec {
            area: input_area,
            title: &tr(strings::KEY_TITLE),
            prefix: glyphs::EMPTY_GUTTER,
            placeholder: None,
            editor,
            masked: true,
        },
        theme,
        hit_map,
    )
}

fn link_style(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::UNDERLINED)
}

fn draw_subscription(frame: &mut Frame<'_>, area: Rect, url: &str, tick: usize, theme: &Theme) {
    let muted = Style::default().fg(theme.text_muted);
    let link = link_style(theme);
    let spinner = SPINNER.get(tick % SPINNER.len()).copied().unwrap_or("⠋");
    let waiting = Line::from(Span::styled(
        format!("{spinner} {}", tr(strings::SUBSCRIPTION_WAITING)),
        muted,
    ));
    let lines: Vec<Line<'static>> = [waiting, Line::default()]
        .into_iter()
        .chain(
            wrap_line(url, area.width.max(1) as usize)
                .into_iter()
                .map(|part| Line::from(Span::styled(part, link))),
        )
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn key_hints(flow: &LoginFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        LoginStage::ChooseProvider if flow.logout && flow.providers.is_empty() => {
            vec![("esc", tr(strings::HINT_CLOSE))]
        }
        LoginStage::ChooseProvider => vec![
            ("↑↓", tr(strings::HINT_CHOOSE)),
            (
                "enter",
                tr(if flow.logout {
                    strings::HINT_REMOVE
                } else {
                    strings::HINT_SELECT
                }),
            ),
            ("esc", tr(strings::HINT_CLOSE)),
        ],
        LoginStage::EnterCredential { .. } => vec![
            ("enter", tr(strings::HINT_SAVE)),
            ("esc", tr(strings::HINT_BACK)),
        ],
        LoginStage::Subscription { .. } => vec![("esc", tr(strings::HINT_BACK))],
        LoginStage::CustomProvider(form) => form.dialog.key_hints(),
    }
}
