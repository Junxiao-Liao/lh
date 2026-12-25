use std::path::Path;

use lh_core::api::project_state::user_state_roots;
use ratatui::{Frame, layout::Rect};

use super::{
    strings,
    view::{SkillRow, SkillsView},
};
use crate::{
    paths::short_path,
    theme::Theme,
    ui::{
        HitMap, HitTarget, PickListSpec, PickRow, ScreenWithInput, draw_empty_screen,
        draw_pick_list, strings::NO_MATCH, tr, tr_replace,
    },
};

pub struct SkillsDrawSpec<'a> {
    pub view: &'a SkillsView,
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub dragging: bool,
}

pub fn draw_skills_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &SkillsDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenWithInput {
    let view = spec.view;
    let title = tr(strings::TITLE);
    let screen = draw_empty_screen(frame, area, &[&title], &key_hints(view), theme, hit_map);
    let rows: Vec<PickRow> = view
        .visible_rows()
        .into_iter()
        .enumerate()
        .map(|(position, row)| PickRow {
            name: row.name.clone(),
            detail: row.detail.clone(),
            detail_color: (!row.is_usable).then_some(theme.warning),
            about: about(row, spec),
            target: HitTarget::SkillRow(position),
        })
        .collect();
    let empty_text = if view.rows.is_empty() {
        let global = user_state_roots(spec.home).global_skills_dir();
        let global = short_path(&global, spec.workspace_root, spec.home);
        tr_replace(strings::EMPTY, &[("%{global}", &global)])
    } else {
        tr(NO_MATCH)
    };
    let input = draw_pick_list(
        frame,
        screen.body_area,
        &PickListSpec {
            search: Some(&view.list.search),
            rows: &rows,
            selected: Some(view.list.selection.selected_position()),
            empty_text: &empty_text,
            notice: None,
            scroll: view.list.scroll_offset,
            dragging: spec.dragging,
        },
        theme,
        hit_map,
    );
    ScreenWithInput { input, screen }
}

fn key_hints(view: &SkillsView) -> Vec<(&'static str, String)> {
    let choose = ("↑↓", tr(strings::HINT_CHOOSE));
    let use_skill = ("enter", tr(strings::HINT_USE));
    let is_usable = view.selected_row().is_some_and(|row| row.is_usable);
    [choose]
        .into_iter()
        .chain(is_usable.then_some(use_skill))
        .chain([("esc", tr(strings::HINT_CLOSE))])
        .collect()
}

fn about(row: &SkillRow, spec: &SkillsDrawSpec<'_>) -> String {
    let path = shown_path(row.path.as_deref(), spec);
    let has_more_lines = row.description.trim().lines().count() > 1;
    if has_more_lines || (!row.is_usable && !row.description.is_empty()) {
        format!("{}\n{path}", row.description.trim())
    } else {
        path
    }
}

fn shown_path(path: Option<&Path>, spec: &SkillsDrawSpec<'_>) -> String {
    path.map_or_else(
        || tr(strings::BUILT_IN),
        |path| short_path(path, spec.workspace_root, spec.home),
    )
}
