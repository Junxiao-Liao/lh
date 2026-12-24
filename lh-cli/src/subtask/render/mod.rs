mod select;
mod task;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use self::{
    select::{SelectAgentSpec, draw_select},
    task::draw_task,
};
use crate::{
    subtask::{
        flow::{SubtaskFlow, SubtaskStage},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, KeyHint, OverlayInputMetrics, ScreenFrame, ScreenRenderMetrics,
        register_action_bar_keys, render_action_bar_with_hits, render_screen_with_metrics_hits,
    },
};

pub struct SubtaskOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub(super) fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub fn draw_subtask_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &SubtaskFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> SubtaskOverlayRender {
    let width = area.width as usize;
    let hint_pairs = hint_pairs(flow);
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let (step, selected_agent) = match &flow.stage {
        SubtaskStage::SelectAgent { .. } => (tr(strings::STEP_SELECT), None),
        SubtaskStage::EnterTask { agent, .. } => (tr(strings::STEP_TASK), Some(agent.clone())),
    };
    let right_chips = selected_agent.map_or_default(|agent| {
        vec![Span::styled(
            format!(" {agent} "),
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD),
        )]
    });
    let title = tr(strings::SUBTASK_TITLE);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[title.as_str(), step.as_str()],
            right_chips,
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
        return SubtaskOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    match &flow.stage {
        SubtaskStage::SelectAgent {
            selection,
            agents,
            filter_editor,
        } => {
            let input = draw_select(
                frame,
                &SelectAgentSpec {
                    area: body,
                    flow,
                    selection,
                    agents,
                    filter_editor,
                    theme,
                    dragging,
                },
                hit_map,
            );
            SubtaskOverlayRender {
                input,
                screen: metrics,
            }
        }
        SubtaskStage::EnterTask { agent, editor, .. } => {
            let input = draw_task(
                frame,
                &task::TaskDrawSpec {
                    area: body,
                    flow,
                    agent,
                    editor,
                },
                theme,
                hit_map,
            );
            SubtaskOverlayRender {
                input,
                screen: metrics,
            }
        }
    }
}

fn hint_pairs(flow: &SubtaskFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        SubtaskStage::SelectAgent { selection, .. } => {
            let mut hints = vec![("↑↓", tr(strings::HINT_CHOOSE))];
            if !selection.is_empty() {
                hints.push(("enter", tr(strings::HINT_SELECT)));
            }
            hints.push(("esc", tr(strings::HINT_CLOSE)));
            hints
        }
        SubtaskStage::EnterTask { .. } => vec![
            ("enter", tr(strings::HINT_LAUNCH)),
            ("esc", tr(strings::HINT_BACK)),
        ],
    }
}
