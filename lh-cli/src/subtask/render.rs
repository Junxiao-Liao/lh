use ratatui::{Frame, layout::Rect};

use super::{
    flow::{SubtaskFlow, agent_detail},
    strings,
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, InlineFieldSpec, PickListSpec, PickRow, ScreenWithInput,
        StatusBannerTone, draw_empty_screen, draw_inline_field, draw_notice, draw_pick_list,
        glyphs, split_top, strings::NO_MATCH, tr,
    },
};

const INPUT_HEIGHT: u16 = 3;

pub fn draw_subtask_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &SubtaskFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> ScreenWithInput {
    let title = tr(strings::SUBTASK_TITLE);
    let chosen_agent = flow.prompt.as_ref().map(|prompt| prompt.agent.as_str());
    let breadcrumbs: Vec<&str> = [title.as_str()].into_iter().chain(chosen_agent).collect();
    let screen = draw_empty_screen(frame, area, &breadcrumbs, &key_hints(flow), theme, hit_map);
    let notice = flow
        .warning
        .as_deref()
        .map(|text| (text, StatusBannerTone::Warning));
    let Some(prompt) = &flow.prompt else {
        let input = draw_pick_list(
            frame,
            screen.body_area,
            &PickListSpec {
                search: Some(&flow.list.search),
                rows: &agent_rows(flow),
                selected: Some(flow.list.selection.selected_position()),
                empty_text: &tr(NO_MATCH),
                notice,
                scroll: flow.list.scroll_offset,
                dragging,
            },
            theme,
            hit_map,
        );
        return ScreenWithInput { input, screen };
    };
    let (input_area, rest) = split_top(screen.body_area, INPUT_HEIGHT);
    draw_notice(frame, rest, notice, theme, hit_map);
    let input = draw_inline_field(
        frame,
        InlineFieldSpec {
            area: input_area,
            title: &tr(strings::TASK_TITLE),
            prefix: glyphs::EMPTY_GUTTER,
            placeholder: Some(&tr(strings::TASK_PLACEHOLDER)),
            editor: &prompt.editor,
            masked: false,
        },
        theme,
        hit_map,
    );
    ScreenWithInput { input, screen }
}

fn agent_rows(flow: &SubtaskFlow) -> Vec<PickRow> {
    flow.list
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| flow.agents.get(*index))
        .enumerate()
        .map(|(position, agent)| PickRow {
            name: agent.name.clone(),
            detail: agent_detail(agent),
            detail_color: None,
            about: agent.description.clone(),
            target: HitTarget::SubtaskRow(position),
        })
        .collect()
}

fn key_hints(flow: &SubtaskFlow) -> Vec<(&'static str, String)> {
    if flow.prompt.is_some() {
        vec![
            ("enter", tr(strings::HINT_LAUNCH)),
            ("esc", tr(strings::HINT_BACK)),
        ]
    } else {
        vec![
            ("↑↓", tr(strings::HINT_CHOOSE)),
            ("enter", tr(strings::HINT_SELECT)),
            ("esc", tr(strings::HINT_CLOSE)),
        ]
    }
}
