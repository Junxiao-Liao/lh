use ratatui::{Frame, layout::Rect, widgets::Paragraph};

use crate::{
    app::state::{AppState, SessionState},
    ui::{HitMap, HitTarget, ScrollZone, ScrollbarState, ScrollbarZone, render_scrollbar},
};

pub(super) fn draw_tasks_footer(
    frame: &mut Frame<'_>,
    state: &AppState,
    session: &SessionState,
    tasks_area: Rect,
    hit_map: &mut HitMap,
) {
    let rendered_tasks = crate::tasks::footer_lines(
        &crate::tasks::FooterRenderSpec {
            tasks: &session.tasks,
            children: &session.children,
            footer: &state.footer,
            width: tasks_area.width as usize,
            max_height: tasks_area.height as usize,
        },
        &state.theme,
        state.tick,
    );
    let show_tasks_scrollbar =
        rendered_tasks.total_items > rendered_tasks.rows.len() && !rendered_tasks.rows.is_empty();
    hit_map.push_scroll_zone(tasks_area, ScrollZone::TasksFooter);
    let selection_width = if show_tasks_scrollbar {
        tasks_area.width.saturating_sub(1)
    } else {
        tasks_area.width
    };
    hit_map.push_selection_region(Rect::new(
        tasks_area.x,
        tasks_area.y,
        selection_width,
        tasks_area.height,
    ));
    let row_width = tasks_area.width.saturating_sub(1).max(1);
    for (row_offset, absolute_index) in &rendered_tasks.rows {
        hit_map.push_target(
            Rect::new(
                tasks_area.x,
                tasks_area.y.saturating_add(*row_offset as u16),
                row_width,
                1,
            ),
            HitTarget::TaskFooterRow(*absolute_index),
        );
    }
    if !state.footer.focused && rendered_tasks.total_items > 0 && tasks_area.width >= 10 {
        let cue_width = 8u16;
        hit_map.push_target(
            Rect::new(
                tasks_area.right().saturating_sub(cue_width),
                tasks_area.y,
                cue_width,
                1,
            ),
            HitTarget::TasksFooterFocus,
        );
    }
    if let Some(action_bar) = &rendered_tasks.action_bar {
        let action_row = tasks_area.bottom().saturating_sub(1);
        for (start, end, index) in &action_bar.hint_ranges {
            let key = match index {
                0 => Some(crate::terminal::Key::Enter),
                1 => Some(crate::terminal::Key::Esc),
                _ => None,
            };
            if let Some(key) = key {
                hit_map.push_target(
                    Rect::new(
                        tasks_area.x.saturating_add(*start),
                        action_row,
                        end.saturating_sub(*start),
                        1,
                    ),
                    HitTarget::MainKey(key),
                );
            }
        }
    }
    frame.render_widget(Paragraph::new(rendered_tasks.lines), tasks_area);
    if show_tasks_scrollbar && let Some((first_row, _)) = rendered_tasks.rows.first() {
        let track = Rect::new(
            tasks_area.x,
            tasks_area.y.saturating_add(*first_row as u16),
            tasks_area.width,
            rendered_tasks.rows.len() as u16,
        );
        if let Some(scrollbar) = render_scrollbar(
            frame,
            track,
            ScrollbarState {
                total_items: rendered_tasks.total_items,
                viewport_items: rendered_tasks.rows.len(),
                offset: rendered_tasks.offset,
            },
            &state.theme,
            state.active_scrollbar_drag == Some(ScrollbarZone::TasksFooter),
        ) {
            hit_map.push_scrollbar(
                ScrollbarZone::TasksFooter,
                scrollbar,
                rendered_tasks.rows.len(),
            );
        }
    }
}
