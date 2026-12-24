mod rows;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use self::rows::draw_plan_list;
use crate::{
    composer::Editor,
    plans::{checklist::header, editor::PlanEditor, strings},
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, glyphs, register_action_bar_keys, render_action_bar_with_hits,
        render_input_line, render_screen_with_metrics_hits, render_section_box, truncate_ellipsis,
    },
};

pub struct PlanOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub(super) fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub(super) fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

pub fn draw_plan_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> PlanOverlayRender {
    let width = area.width as usize;
    let hint_pairs = hint_texts(editor);
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[&tr(strings::CRUMB)],
            right_chips: Vec::new(),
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
        return PlanOverlayRender {
            input: None,
            screen: metrics,
        };
    }

    if editor.edit.is_some() {
        return draw_plan_editing_body(frame, metrics, editor, theme, hit_map, dragging);
    }

    if body.width < 12 || body.height < 4 {
        return PlanOverlayRender {
            input: None,
            screen: metrics,
        };
    }

    draw_plan_header(frame, body, editor, theme);
    let message_height = if editor.message.is_some() && body.height >= 7 {
        1
    } else {
        0
    };
    let list_y = body.y.saturating_add(2);
    let list_height = body.height.saturating_sub(2 + message_height);
    let list_area = Rect::new(body.x, list_y, body.width, list_height);
    draw_plan_list(frame, list_area, editor, theme, hit_map, dragging);

    if message_height > 0
        && let Some(message) = &editor.message
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_ellipsis(message, body.width as usize),
                Style::default().fg(if editor.message_is_error {
                    theme.warning
                } else {
                    theme.success
                }),
            ))),
            Rect::new(body.x, list_y.saturating_add(list_height), body.width, 1),
        );
    }
    PlanOverlayRender {
        input: None,
        screen: metrics,
    }
}

fn draw_plan_editing_body(
    frame: &mut Frame<'_>,
    screen: ScreenRenderMetrics,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> PlanOverlayRender {
    let body = screen.body_area;
    let (edit_height, input) = draw_plan_edit(frame, body, editor, theme, hit_map);
    let mut y = body.y.saturating_add(edit_height);
    let mut remaining = body.height.saturating_sub(edit_height);

    if remaining > 0
        && let Some(message) = &editor.message
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_ellipsis(message, body.width as usize),
                Style::default().fg(if editor.message_is_error {
                    theme.warning
                } else {
                    theme.success
                }),
            ))),
            Rect::new(body.x, y, body.width, 1),
        );
        y = y.saturating_add(1);
        remaining = remaining.saturating_sub(1);
    }

    if remaining >= 4 {
        draw_plan_header(
            frame,
            Rect::new(body.x, y, body.width, remaining),
            editor,
            theme,
        );
        y = y.saturating_add(1);
        remaining = remaining.saturating_sub(1);
    }
    if remaining > 0 {
        draw_plan_list(
            frame,
            Rect::new(body.x, y, body.width, remaining),
            editor,
            theme,
            hit_map,
            dragging,
        );
    }

    PlanOverlayRender { input, screen }
}

fn draw_plan_edit(
    frame: &mut Frame<'_>,
    body: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> (u16, Option<OverlayInputMetrics>) {
    let Some(edit) = &editor.edit else {
        return (0, None);
    };
    if body.height >= 3 {
        let edit_area = Rect::new(body.x, body.y, body.width, 3);
        let (inner, _) = render_section_box(
            frame,
            edit_area,
            &PanelSpec {
                title: Some(&tr(strings::EDIT_TITLE)),
                badge: None,
                focused: true,
                tone: PanelTone::Accent,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        );
        hit_map.push_selection_region(inner);
        let input = render_plan_input(frame, inner, edit, theme, hit_map);
        return (3, input);
    }
    let input_area = Rect::new(body.x, body.y, body.width, 1);
    let input = render_plan_input(frame, input_area, edit, theme, hit_map);
    (1, input)
}

fn render_plan_input(
    frame: &mut Frame<'_>,
    area: Rect,
    edit: &Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    frame.render_widget(
        Paragraph::new(render_input_line(
            glyphs::FOCUS_GUTTER,
            None,
            edit,
            false,
            area.width as usize,
            theme,
        )),
        area,
    );
    let input = OverlayInputMetrics {
        row: area.y,
        start_col: area.x,
        inner_width: area.width as usize,
        prefix_cols: display_width(glyphs::FOCUS_GUTTER),
        masked: false,
    };
    hit_map.push_target(
        Rect::new(area.x, area.y, area.width, 1),
        HitTarget::InlineInput(input),
    );
    Some(input)
}

fn draw_plan_header(frame: &mut Frame<'_>, area: Rect, editor: &PlanEditor, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let header_line = Line::from(vec![
        Span::styled(
            header(&editor.entries),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  [{}]", tr(strings::SYSTEM_NOTE)),
            Style::default().fg(theme.text_faint),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(header_line),
        Rect::new(area.x, area.y, area.width, 1),
    );
}

fn hint_texts(editor: &PlanEditor) -> Vec<(&'static str, String)> {
    if editor.edit.is_some() {
        return vec![
            ("enter", tr(strings::HINT_SAVE)),
            ("esc", tr(strings::HINT_CANCEL)),
        ];
    }
    if editor.entries.is_empty() {
        return vec![
            ("a", tr(strings::HINT_ADD)),
            ("esc", tr(strings::HINT_CLOSE)),
        ];
    }
    vec![
        ("enter", tr(strings::HINT_EDIT)),
        ("space", tr(strings::HINT_STATUS)),
        ("p", tr(strings::HINT_PRIORITY)),
        ("a", tr(strings::HINT_ADD)),
        ("d", tr(strings::HINT_DELETE)),
        ("esc", tr(strings::HINT_CLOSE)),
    ]
}
