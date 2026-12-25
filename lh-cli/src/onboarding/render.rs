use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    flow::{OnboardingFlow, OpenChoice, QuitChoice, SetupItem, SetupValues},
    strings,
};
use crate::{
    config::value_meaning,
    theme::Theme,
    ui::{
        HitMap, HitTarget, PickListSpec, PickRow, ScreenRenderMetrics, StatusBannerTone,
        display_width, draw_empty_screen_with_scope, draw_notice, draw_pick_list, filled_style,
        glyphs, split_top, tr,
    },
};

const QUIT_BUTTON_HEIGHT: u16 = 1;

pub fn draw_onboarding_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    values: &SetupValues<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let setup = tr(strings::BREADCRUMB);
    let open_item = flow
        .open_choice
        .as_ref()
        .map(|choice| tr(name_key(choice.item)));
    let breadcrumbs: Vec<&str> = [setup.as_str()]
        .into_iter()
        .chain(open_item.as_deref())
        .collect();
    let screen = draw_empty_screen_with_scope(
        frame,
        area,
        (&breadcrumbs, flow.scope),
        &key_hints(flow, values),
        theme,
        hit_map,
    );
    let body = match flow.quit_question {
        Some(choice) => draw_quit_question(frame, screen.body_area, choice, theme, hit_map),
        None => screen.body_area,
    };
    let rows: Vec<PickRow> = match &flow.open_choice {
        Some(choice) => choice_rows(choice, values),
        None => SetupItem::ALL
            .iter()
            .map(|item| item_row(*item, values, theme))
            .collect(),
    };
    draw_pick_list(
        frame,
        body,
        &PickListSpec {
            search: None,
            rows: &rows,
            selected: flow.quit_question.is_none().then(|| flow.selected_row()),
            empty_text: "",
            notice: flow
                .error
                .as_deref()
                .map(|error| (error, StatusBannerTone::Error)),
            scroll: None,
            dragging: false,
        },
        theme,
        hit_map,
    );
    screen
}

fn key_hints(flow: &OnboardingFlow, values: &SetupValues<'_>) -> Vec<(&'static str, String)> {
    if flow.quit_question.is_some() {
        return vec![
            ("←→", tr(strings::HINT_CHOOSE)),
            ("enter", tr(strings::HINT_SELECT)),
            ("esc", tr(strings::HINT_BACK)),
        ];
    }
    let (enter, esc) = if flow.open_choice.is_some() {
        (strings::HINT_SELECT, strings::HINT_BACK)
    } else if flow.selected == SetupItem::Start && values.is_ready() {
        (strings::HINT_START, strings::HINT_CLOSE)
    } else {
        (strings::HINT_OPEN, strings::HINT_CLOSE)
    };
    vec![
        ("↑↓", tr(strings::HINT_CHOOSE)),
        ("enter", tr(enter)),
        ("esc", tr(esc)),
    ]
}

fn name_key(item: SetupItem) -> &'static str {
    match item {
        SetupItem::Provider => strings::PROVIDER,
        SetupItem::Model => strings::MODEL,
        SetupItem::Permissions => strings::PERMISSIONS,
        SetupItem::Editing => strings::EDITING,
        SetupItem::Extension => strings::EXTENSION,
        SetupItem::Start => strings::START,
    }
}

fn item_row(item: SetupItem, values: &SetupValues<'_>, theme: &Theme) -> PickRow {
    let done = |text: String| (format!("{} {text}", glyphs::ON), Some(theme.success));
    let missing = |key: &str| (format!("{} {}", glyphs::WARN, tr(key)), Some(theme.warning));
    let (detail, detail_color) = match item {
        SetupItem::Provider if values.connected_providers.is_empty() => {
            missing(strings::PROVIDER_MISSING)
        }
        SetupItem::Provider => done(values.connected_providers.join(", ")),
        SetupItem::Model => values
            .model
            .clone()
            .map_or_else(|| missing(strings::MODEL_MISSING), done),
        SetupItem::Permissions | SetupItem::Editing => (setting_detail(item, values), None),
        SetupItem::Extension => (tr(strings::ADD_YOUR_OWN), None),
        SetupItem::Start => (start_detail(values), None),
    };
    PickRow {
        name: tr(name_key(item)),
        detail,
        detail_color,
        about: String::new(),
        target: HitTarget::OnboardingRow(item as usize),
    }
}

fn setting_detail(item: SetupItem, values: &SetupValues<'_>) -> String {
    let value = values.setting_value(item);
    let meaning = item
        .setting_key()
        .map_or_default(|key| value_meaning(key, value));
    if meaning.is_empty() {
        value.to_owned()
    } else {
        format!("{value} · {meaning}")
    }
}

fn start_detail(values: &SetupValues<'_>) -> String {
    match (values.connected_providers.is_empty(), &values.model) {
        (true, None) => tr(strings::START_NEEDS_BOTH),
        (true, Some(_)) => tr(strings::START_NEEDS_PROVIDER),
        (false, None) => tr(strings::START_NEEDS_MODEL),
        (false, Some(_)) => String::new(),
    }
}

fn choice_rows(choice: &OpenChoice, values: &SetupValues<'_>) -> Vec<PickRow> {
    let in_use = values.setting_value(choice.item);
    choice
        .values
        .iter()
        .enumerate()
        .map(|(row, value)| {
            let mark = if value == in_use {
                glyphs::CHOSEN
            } else {
                glyphs::NOT_CHOSEN
            };
            PickRow {
                name: format!("{mark} {value}"),
                detail: choice
                    .item
                    .setting_key()
                    .map_or_default(|key| value_meaning(key, value)),
                detail_color: None,
                about: String::new(),
                target: HitTarget::OnboardingRow(row),
            }
        })
        .collect()
}

fn draw_quit_question(
    frame: &mut Frame<'_>,
    area: Rect,
    choice: QuitChoice,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Rect {
    let question = tr(strings::QUIT_QUESTION);
    let notice = Some((question.as_str(), StatusBannerTone::Warning));
    let below = draw_notice(frame, area, notice, theme, hit_map);
    let (row, rest) = split_top(below, QUIT_BUTTON_HEIGHT);
    let mut spans = vec![Span::raw(glyphs::EMPTY_GUTTER)];
    let mut column = display_width(glyphs::EMPTY_GUTTER) as u16;
    for (button, label) in [
        (QuitChoice::Stay, strings::QUIT_STAY),
        (QuitChoice::Exit, strings::QUIT_EXIT),
    ] {
        let text = format!("[ {} ]", tr(label));
        let width = display_width(&text) as u16;
        let style = if button == choice {
            filled_style(theme)
        } else {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        };
        hit_map.push_target(
            Rect::new(row.x + column, row.y, width, 1),
            HitTarget::OnboardingQuit(button),
        );
        spans.extend([Span::styled(text, style), Span::raw("  ")]);
        column += width + 2;
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), row);
    split_top(rest, 1).1
}
