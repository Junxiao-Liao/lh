use ratatui::{Frame, layout::Rect, style::Style, text::Span};

use super::{checklist::progress, editor::PlanEditor, rows::draw_plan_list, strings};
use crate::{
    theme::Theme,
    ui::{
        HitMap, InlineFieldSpec, ScreenWithInput, StatusBannerTone, draw_empty_screen_with_chips,
        draw_inline_field, draw_notice, glyphs, split_top, tr,
    },
};

const INPUT_HEIGHT: u16 = 3;

pub fn draw_plan_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &PlanEditor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> ScreenWithInput {
    let chips = if editor.entries.is_empty() {
        Vec::new()
    } else {
        vec![Span::styled(
            progress(&editor.entries),
            Style::default().fg(theme.text_muted),
        )]
    };
    let screen = draw_empty_screen_with_chips(
        frame,
        area,
        (&[&tr(strings::CRUMB)], chips),
        &key_hints(editor),
        theme,
        hit_map,
    );
    let notice = editor
        .message
        .as_deref()
        .map(|text| (text, StatusBannerTone::Warning));
    let body = draw_notice(frame, screen.body_area, notice, theme, hit_map);
    let input_height = if editor.edit.is_some() {
        INPUT_HEIGHT.min(body.height)
    } else {
        0
    };
    let (list_area, input_area) = split_top(body, body.height - input_height);
    draw_plan_list(frame, list_area, editor, theme, hit_map, dragging);
    let input = editor.edit.as_ref().and_then(|edit| {
        draw_inline_field(
            frame,
            InlineFieldSpec {
                area: input_area,
                title: &tr(strings::EDIT_TITLE),
                prefix: glyphs::EMPTY_GUTTER,
                placeholder: None,
                editor: edit,
                masked: false,
            },
            theme,
            hit_map,
        )
    });
    ScreenWithInput { input, screen }
}

fn key_hints(editor: &PlanEditor) -> Vec<(&'static str, String)> {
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
