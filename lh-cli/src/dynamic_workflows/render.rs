use std::path::Path;

use lh_core::api::project_state::user_state_roots;
use ratatui::{Frame, layout::Rect};

use super::{
    flow::{DynamicWorkflowEntry, DynamicWorkflowFlow, origin_name},
    progress::{SEPARATOR, WorkflowProgress},
    run_render::{RunDrawSpec, draw_run},
    run_state::{run_state_color, run_state_name},
    run_view::RunView,
    strings,
};
use crate::{
    paths::short_path,
    theme::Theme,
    ui::{
        HitMap, HitTarget, InlineFieldSpec, PickListSpec, PickRow, ScreenWithInput,
        draw_empty_screen, draw_inline_field, draw_pick_list, glyphs, local_time, on_one_line,
        split_top, strings::NO_MATCH, tr, tr_replace,
    },
};

const INPUT_HEIGHT: u16 = 3;

pub struct DynamicWorkflowDrawSpec<'a> {
    pub flow: &'a DynamicWorkflowFlow,
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub tick: u64,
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
    let chosen = match (&flow.run, &flow.arguments) {
        (Some(run), _) => Some(on_one_line(&run.details.overview.name)),
        (None, arguments) => arguments
            .as_ref()
            .map(|arguments| arguments.file.name.clone()),
    };
    let breadcrumbs: Vec<&str> = [title.as_str()]
        .into_iter()
        .chain(chosen.as_deref())
        .collect();
    let screen = draw_empty_screen(frame, area, &breadcrumbs, &key_hints(flow), theme, hit_map);
    if let Some(run) = &flow.run {
        let spec = RunDrawSpec {
            run,
            tick: spec.tick,
            dragging: spec.dragging,
        };
        let input = draw_run(frame, screen.body_area, &spec, theme, hit_map);
        return ScreenWithInput { input, screen };
    }
    let input = match &flow.arguments {
        None => draw_pick_list(
            frame,
            screen.body_area,
            &PickListSpec {
                search: Some(&flow.list.search),
                rows: &entry_rows(spec, theme),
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
    if !spec.flow.files.is_empty() || !spec.flow.runs.is_empty() {
        return tr(NO_MATCH);
    }
    let global = user_state_roots(spec.home).global_dynamic_workflows_dir();
    let global = short_path(&global, spec.workspace_root, spec.home);
    tr_replace(strings::EMPTY, &[("%{global}", &global)])
}

fn entry_rows(spec: &DynamicWorkflowDrawSpec<'_>, theme: &Theme) -> Vec<PickRow> {
    let flow = spec.flow;
    flow.list
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| flow.entry(*index))
        .enumerate()
        .map(|(position, entry)| entry_row(&entry, position, spec, theme))
        .collect()
}

fn entry_row(
    entry: &DynamicWorkflowEntry<'_>,
    position: usize,
    spec: &DynamicWorkflowDrawSpec<'_>,
    theme: &Theme,
) -> PickRow {
    let target = HitTarget::DynamicWorkflowRow(position);
    match entry {
        DynamicWorkflowEntry::Run(run) => PickRow {
            name: on_one_line(&run.name),
            detail: [
                run_state_name(run.state),
                WorkflowProgress::from(*run).text(),
            ]
            .join(SEPARATOR),
            detail_color: Some(run_state_color(run.state, theme)),
            about: local_time(run.started_at.0),
            target,
        },
        DynamicWorkflowEntry::Script(file) => PickRow {
            name: file.name.clone(),
            detail: origin_name(file.origin),
            detail_color: None,
            about: short_path(&file.path, spec.workspace_root, spec.home),
            target,
        },
    }
}

fn key_hints(flow: &DynamicWorkflowFlow) -> Vec<(&'static str, String)> {
    let hints: Vec<(&'static str, &str)> = if let Some(run) = &flow.run {
        run_key_hints(run)
    } else if flow.arguments.is_some() {
        vec![("enter", strings::HINT_RUN), ("esc", strings::HINT_BACK)]
    } else if flow.files.is_empty() && flow.runs.is_empty() {
        vec![("esc", strings::HINT_CLOSE)]
    } else {
        vec![
            ("↑↓", strings::HINT_CHOOSE),
            ("enter", strings::HINT_SELECT),
            ("esc", strings::HINT_CLOSE),
        ]
    };
    hints
        .into_iter()
        .map(|(key, label)| (key, tr(label)))
        .collect()
}

fn run_key_hints(run: &RunView) -> Vec<(&'static str, &'static str)> {
    if let Some(form) = &run.save_form {
        let enter = if form.has_next_step() {
            strings::HINT_NEXT
        } else {
            strings::HINT_SAVE
        };
        return vec![("enter", enter), ("esc", strings::HINT_BACK)];
    }
    let open = if run.selected_agent().is_some() {
        strings::HINT_OPEN
    } else {
        strings::HINT_TEXT
    };
    [
        (true, "↑↓", strings::HINT_CHOOSE),
        (run.can_open(), "enter", open),
        (run.can_stop(), "x", strings::HINT_STOP),
        (run.can_resume(), "r", strings::HINT_RESUME),
        (run.can_save(), "s", strings::HINT_SAVE),
        (true, "esc", strings::HINT_BACK),
    ]
    .into_iter()
    .filter_map(|(applies, key, label)| applies.then_some((key, label)))
    .collect()
}
