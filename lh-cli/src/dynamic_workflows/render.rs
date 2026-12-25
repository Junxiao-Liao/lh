use std::path::Path;

use lh_core::api::project_state::user_state_roots;
use ratatui::{Frame, layout::Rect};

use super::{
    flow::{DynamicWorkflowFlow, origin_name},
    strings,
};
use crate::{
    paths::short_path,
    theme::Theme,
    ui::{
        HitMap, HitTarget, InlineFieldSpec, PickListSpec, PickRow, ScreenWithInput,
        draw_empty_screen, draw_inline_field, draw_pick_list, glyphs, split_top, strings::NO_MATCH,
        tr, tr_replace,
    },
};

const INPUT_HEIGHT: u16 = 3;

pub struct DynamicWorkflowDrawSpec<'a> {
    pub flow: &'a DynamicWorkflowFlow,
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub dragging: bool,
}

pub fn draw_dynamic_workflow_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &DynamicWorkflowDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenWithInput {
    let flow = spec.flow;
    let title = tr(strings::DYNAMIC_WORKFLOW_TITLE);
    let chosen_file = flow
        .arguments
        .as_ref()
        .map(|arguments| arguments.file.name.as_str());
    let breadcrumbs: Vec<&str> = [title.as_str()].into_iter().chain(chosen_file).collect();
    let screen = draw_empty_screen(frame, area, &breadcrumbs, &key_hints(flow), theme, hit_map);
    let input = match &flow.arguments {
        None => draw_pick_list(
            frame,
            screen.body_area,
            &PickListSpec {
                search: Some(&flow.list.search),
                rows: &file_rows(spec),
                selected: Some(flow.list.selection.selected_position()),
                empty_text: &empty_text(spec),
                notice: None,
                scroll: flow.list.scroll_offset,
                dragging: spec.dragging,
            },
            theme,
            hit_map,
        ),
        Some(arguments) => draw_inline_field(
            frame,
            InlineFieldSpec {
                area: split_top(screen.body_area, INPUT_HEIGHT).0,
                title: &tr(strings::ARGUMENTS_TITLE),
                prefix: glyphs::EMPTY_GUTTER,
                placeholder: Some(&tr(strings::ARGUMENTS_PLACEHOLDER)),
                editor: &arguments.editor,
                masked: false,
            },
            theme,
            hit_map,
        ),
    };
    ScreenWithInput { input, screen }
}

fn empty_text(spec: &DynamicWorkflowDrawSpec<'_>) -> String {
    if !spec.flow.files.is_empty() {
        return tr(NO_MATCH);
    }
    let global = user_state_roots(spec.home).global_dynamic_workflows_dir();
    let global = short_path(&global, spec.workspace_root, spec.home);
    tr_replace(strings::EMPTY, &[("%{global}", &global)])
}

fn file_rows(spec: &DynamicWorkflowDrawSpec<'_>) -> Vec<PickRow> {
    let flow = spec.flow;
    flow.list
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| flow.files.get(*index))
        .enumerate()
        .map(|(position, file)| PickRow {
            name: file.name.clone(),
            detail: origin_name(file.origin),
            detail_color: None,
            about: short_path(&file.path, spec.workspace_root, spec.home),
            target: HitTarget::DynamicWorkflowRow(position),
        })
        .collect()
}

fn key_hints(flow: &DynamicWorkflowFlow) -> Vec<(&'static str, String)> {
    if flow.arguments.is_some() {
        vec![
            ("enter", tr(strings::HINT_RUN)),
            ("esc", tr(strings::HINT_BACK)),
        ]
    } else if flow.files.is_empty() {
        vec![("esc", tr(strings::HINT_CLOSE))]
    } else {
        vec![
            ("↑↓", tr(strings::HINT_CHOOSE)),
            ("enter", tr(strings::HINT_SELECT)),
            ("esc", tr(strings::HINT_CLOSE)),
        ]
    }
}
