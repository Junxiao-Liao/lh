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
        HitMap, HitTarget, PanelSpec, PanelTone, PickColumns, PickRow, PickRows,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, StatusBannerTone, build_breadcrumb_spans,
        display_width, draw_empty_screen_with_chips, draw_muted_lines, draw_notice, draw_pick_rows,
        filled_style, glyphs, register_scope_chips, render_scope_chips, render_section_box,
        render_status_banner, split_top, title_row_right_start, tr, viewport::LineWindowView,
    },
};

const QUIT_BUTTON_HEIGHT: u16 = 1;
const CARD_MAX_WIDTH: u16 = 78;
const CARD_MIN_WIDTH: u16 = 36;
const CARD_BORDER_WIDTH: u16 = 2;
const CARD_BORDER_HEIGHT: u16 = 2;
const COLUMN_GAP_WIDTH: usize = 2;
const SCROLLBAR_WIDTH: usize = 1;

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
    let title_spans = build_breadcrumb_spans(&breadcrumbs, theme);
    let chips = render_scope_chips(flow.scope, theme);
    let scope_label = tr(strings::SCOPE_LABEL);
    let label_spans = vec![
        Span::styled(scope_label, Style::default().fg(theme.text_muted)),
        Span::raw("  "),
    ];
    let label_width = label_spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum::<usize>();
    let mut right_chips = label_spans;
    right_chips.extend(chips.spans.clone());
    let include_label =
        title_row_right_start(&title_spans, &right_chips, area.width as usize).is_some();
    let (shown_right, chip_offset) = if include_label {
        (right_chips, label_width)
    } else {
        (chips.spans.clone(), 0)
    };
    let screen = draw_empty_screen_with_chips(
        frame,
        area,
        (&breadcrumbs, shown_right.clone()),
        &key_hints(flow, values),
        theme,
        hit_map,
    );
    if let Some(start) = title_row_right_start(&title_spans, &shown_right, area.width as usize) {
        let x = area.x.saturating_add((start + chip_offset) as u16);
        register_scope_chips(&chips, x, screen.title_row_y, hit_map);
    }

    let rows: Vec<PickRow> = match &flow.open_choice {
        Some(choice) => choice_rows(choice, values),
        None => SetupItem::ALL
            .iter()
            .map(|item| item_row(*item, values, theme))
            .collect(),
    };
    draw_centered_setup_card(frame, screen.body_area, flow, &rows, theme, hit_map);
    screen
}

struct SetupCardLayout {
    card_width: u16,
    card_height: u16,
    block_height: u16,
    pad_y: u16,
    about_height: u16,
    card_x: u16,
    start_y: u16,
}

fn setup_card_layout(
    area: Rect,
    flow: &OnboardingFlow,
    rows: &[PickRow],
    columns: &PickColumns,
    card_width: u16,
    theme: &Theme,
) -> SetupCardLayout {
    let most_about_lines = rows
        .iter()
        .map(|row| columns.about_lines(row).len() as u16)
        .max()
        .unwrap_or(0);
    let quit_question_text = flow.quit_question.map(|_| tr(strings::QUIT_QUESTION));
    let banner_height = |text: &str, tone: StatusBannerTone| {
        render_status_banner(text, tone, card_width as usize, theme).len() as u16
    };
    let quit_height = quit_question_text.as_deref().map_or(0, |text| {
        banner_height(text, StatusBannerTone::Warning) + QUIT_BUTTON_HEIGHT + 1
    });
    let error_height = flow
        .error
        .as_deref()
        .map_or(0, |error| banner_height(error, StatusBannerTone::Error));
    let overhead = quit_height + error_height;
    let available_for_card = area.height.saturating_sub(overhead);
    let row_count = rows.len() as u16;
    let min_card_height = (row_count + CARD_BORDER_HEIGHT).min(available_for_card);
    let pad_y = u16::from(available_for_card >= row_count + CARD_BORDER_HEIGHT + 2);
    let about_height = most_about_lines.min(
        available_for_card
            .saturating_sub(row_count + CARD_BORDER_HEIGHT + pad_y * 2)
            .min(3),
    );
    let card_height = (row_count + CARD_BORDER_HEIGHT + pad_y * 2 + about_height)
        .max(min_card_height)
        .min(available_for_card);
    let block_height = overhead + card_height;
    SetupCardLayout {
        card_width,
        card_height,
        block_height,
        pad_y,
        about_height,
        card_x: area.x + area.width.saturating_sub(card_width) / 2,
        start_y: area.y + area.height.saturating_sub(block_height) / 2,
    }
}

fn draw_centered_setup_card(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    rows: &[PickRow],
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let card_width = ideal_card_width(rows, area.width);
    let columns = PickColumns::of(rows, card_width.saturating_sub(CARD_BORDER_WIDTH) as usize);
    let layout = setup_card_layout(area, flow, rows, &columns, card_width, theme);
    let mut cursor_area = Rect::new(
        layout.card_x,
        layout.start_y,
        layout.card_width,
        layout.block_height,
    );
    if let Some(choice) = flow.quit_question {
        cursor_area = draw_quit_question(frame, cursor_area, choice, theme, hit_map);
    }
    if let Some(error) = flow.error.as_deref() {
        cursor_area = draw_notice(
            frame,
            cursor_area,
            Some((error, StatusBannerTone::Error)),
            theme,
            hit_map,
        );
    }
    let card_rect = Rect::new(
        cursor_area.x,
        cursor_area.y,
        cursor_area.width,
        layout.card_height.min(cursor_area.height),
    );
    if card_rect.height < 2 {
        return;
    }
    let (inner, _) = render_section_box(
        frame,
        card_rect,
        &PanelSpec {
            title: None,
            badge: None,
            focused: false,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    let (_, after_top_pad) = split_top(inner, layout.pad_y.min(inner.height));
    let inner_content = Rect::new(
        after_top_pad.x,
        after_top_pad.y,
        after_top_pad.width,
        after_top_pad.height.saturating_sub(layout.pad_y),
    );
    let list_height = inner_content
        .height
        .saturating_sub(layout.about_height)
        .max(1.min(inner_content.height));
    let (list_area, about_area) = split_top(inner_content, list_height);
    let selected = flow.quit_question.is_none().then(|| flow.selected_row());
    draw_pick_rows(
        frame,
        list_area,
        &PickRows {
            rows,
            columns: &columns,
            selected,
            view: LineWindowView {
                scroll: None,
                scroll_zone: ScrollZone::OverlayList,
                scrollbar_zone: ScrollbarZone::OverlayList,
                dragging: false,
            },
        },
        theme,
        hit_map,
    );
    if let Some(row) = selected.and_then(|index| rows.get(index))
        && about_area.height > 0
    {
        draw_muted_lines(frame, about_area, columns.about_lines(row), theme);
        hit_map.push_selection_region(about_area);
    }
}

fn ideal_card_width(rows: &[PickRow], available_width: u16) -> u16 {
    let max_name = rows
        .iter()
        .map(|row| display_width(&row.name))
        .max()
        .unwrap_or(0);
    let max_detail = rows
        .iter()
        .map(|row| display_width(&row.detail))
        .max()
        .unwrap_or(0);
    let gap = if max_detail > 0 { COLUMN_GAP_WIDTH } else { 0 };
    let content = max_name
        + gap
        + max_detail
        + display_width(glyphs::FOCUS_GUTTER)
        + SCROLLBAR_WIDTH
        + CARD_BORDER_WIDTH as usize;
    let outer_margin = if available_width <= 62 { 0 } else { 2 };
    let max_allowed = available_width
        .saturating_sub(outer_margin)
        .clamp(1, CARD_MAX_WIDTH);
    let min_allowed = CARD_MIN_WIDTH.min(max_allowed);
    (content.min(u16::MAX as usize) as u16).clamp(min_allowed, max_allowed)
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
