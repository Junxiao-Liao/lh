use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    onboarding::{
        steps::{OnboardingFlow, OnboardingStep, StepStatus},
        strings,
    },
    theme::Theme,
    ui::{HitMap, HitTarget, display_width, glyphs, render_chip_group_with_hits},
};

pub(super) fn draw_step_progress(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let width = area.width as usize;
    let left = format!("lh › {}", rust_i18n::t!("onboarding.breadcrumb_setup"));
    let (items, step_indexes, use_full_labels, decorated_done) =
        select_step_progress(flow, &left, width);
    let separator = " · ";
    let separator_width = display_width(separator);
    let items_width: usize = items.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * items.len().saturating_sub(1)
        + if use_full_labels {
            decorated_done * 2
        } else {
            0
        };
    if items_width + display_width(&left) + 2 > width {
        return;
    }
    let right_start = width.saturating_sub(1 + items_width);
    let gap = right_start.saturating_sub(display_width(&left));
    let mut spans = vec![
        Span::styled(
            left,
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(gap)),
    ];
    let mut column = right_start;
    for (position, item) in items.iter().enumerate() {
        if position > 0 {
            spans.push(Span::styled(
                separator,
                Style::default().fg(theme.text_faint),
            ));
            column += separator_width;
        }
        let (Some(&index), Some(&step)) = (
            step_indexes.get(position),
            step_indexes
                .get(position)
                .and_then(|&idx| OnboardingStep::ALL.get(idx)),
        ) else {
            continue;
        };
        let _ = index;
        let status = flow.status_of(step);
        let text = if status == StepStatus::Done && use_full_labels {
            format!("{} {}", glyphs::ON, item)
        } else {
            item.clone()
        };
        let item_width = display_width(&text);
        let style = if status == StepStatus::Current {
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD)
        } else if status == StepStatus::Done {
            Style::default().fg(theme.success)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(text, style));
        hit_map.push_target(
            Rect::new(
                area.x + column.min(u16::MAX as usize) as u16,
                area.y,
                item_width.min(u16::MAX as usize) as u16,
                1,
            ),
            HitTarget::OnboardingStep(index),
        );
        column += item_width;
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width, 1),
    );
}

pub(super) fn draw_page_header(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &OnboardingFlow,
    description_lines: &[String],
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.height == 0 {
        return;
    }
    let width = area.width as usize;
    let title = flow.current.title();
    let requirement = if flow.current.is_required() {
        rust_i18n::t!(strings::REQUIRED).to_string()
    } else {
        rust_i18n::t!(strings::OPTIONAL).to_string()
    };
    let requirement_color = if flow.current.is_required() {
        theme.warning
    } else {
        theme.text_muted
    };
    let scope_index = match flow.scope {
        lh_core::api::config::WriteScope::Project => 0,
        lh_core::api::config::WriteScope::Global => 1,
    };
    let chips = render_chip_group_with_hits(
        "scope",
        &["[project]", "[global]"],
        scope_index,
        Some("ctrl+s"),
        theme,
    );
    let chips_width: usize = chips
        .spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    let right_start = width.saturating_sub(1 + chips_width);
    let left_width = display_width(glyphs::EMPTY_GUTTER)
        + display_width(&title)
        + 2
        + display_width(&requirement)
        + 2;
    let (chip_x, chip_y) = if right_start > left_width {
        (right_start, area.y)
    } else {
        (0, area.y + 1)
    };
    let spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            title,
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!("[{requirement}]"),
            Style::default().fg(requirement_color),
        ),
    ];
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width, 1),
    );
    if chip_y < area.y + area.height && chip_x < width {
        frame.render_widget(
            Paragraph::new(Line::from(chips.spans)),
            Rect::new(
                area.x + chip_x.min(u16::MAX as usize) as u16,
                chip_y,
                (width - chip_x).min(u16::MAX as usize) as u16,
                1,
            ),
        );
    }
    for (start, end, index) in chips.ranges {
        if chip_x + end <= width {
            hit_map.push_target(
                Rect::new(
                    area.x + (chip_x + start).min(u16::MAX as usize) as u16,
                    chip_y,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ChipOption { group: 0, index },
            );
        }
    }
    let description_row_offset = if chip_y == area.y { 1 } else { 2 };
    for (index, line) in description_lines.iter().enumerate() {
        let row = area.y + description_row_offset + index as u16;
        if row >= area.y + area.height {
            break;
        }
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("{}{line}", glyphs::EMPTY_GUTTER),
                Style::default().fg(theme.text_muted),
            ))),
            Rect::new(area.x, row, area.width, 1),
        );
    }
}

fn select_step_progress(
    flow: &OnboardingFlow,
    left: &str,
    width: usize,
) -> (Vec<String>, Vec<usize>, bool, usize) {
    let full: Vec<String> = OnboardingStep::ALL
        .iter()
        .map(|step| format!("{} {}", step.number(), step.label()))
        .collect();
    let compact: Vec<String> = OnboardingStep::ALL
        .iter()
        .map(|step| step.number().to_string())
        .collect();
    let separator_width = display_width(" · ");
    let decorated_done = OnboardingStep::ALL
        .iter()
        .filter(|step| flow.status_of(**step) == StepStatus::Done)
        .count();
    let full_width: usize = full.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * (full.len() - 1)
        + decorated_done * 2;
    let compact_width: usize = compact
        .iter()
        .map(|item| display_width(item))
        .sum::<usize>()
        + separator_width * (compact.len() - 1);
    let available = width.saturating_sub(display_width(left) + 4);
    let use_full_labels = full_width <= available;
    let items = if use_full_labels {
        full
    } else if compact_width <= available {
        compact
    } else {
        vec![
            rust_i18n::t!(
                "onboarding.step_compact",
                number = flow.current.number(),
                total = OnboardingStep::ALL.len()
            )
            .to_string(),
        ]
    };
    let step_indexes: Vec<usize> = if items.len() == OnboardingStep::ALL.len() {
        OnboardingStep::ALL
            .iter()
            .map(|step| step.index())
            .collect()
    } else {
        vec![flow.current.index()]
    };
    (items, step_indexes, use_full_labels, decorated_done)
}
