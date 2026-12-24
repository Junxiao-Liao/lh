mod args;
mod select;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use self::{
    args::draw_arguments,
    select::{SelectWorkflowSpec, draw_select},
};
use crate::{
    dynamic_workflows::{
        flow::{DynamicWorkflowFlow, DynamicWorkflowStage},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, KeyHint, OverlayInputMetrics, ScreenFrame, ScreenRenderMetrics,
        register_action_bar_keys, render_action_bar_with_hits, render_screen_with_metrics_hits,
    },
};

pub struct DynamicWorkflowOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub(super) fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub fn draw_dynamic_workflow_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &DynamicWorkflowFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> DynamicWorkflowOverlayRender {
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
    let (step, selected_name) = match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow { .. } => (tr(strings::STEP_SELECT), None),
        DynamicWorkflowStage::EnterArguments { file, .. } => {
            (tr(strings::STEP_ARGUMENTS), Some(file.name.clone()))
        }
    };
    let right_chips = selected_name.map_or_default(|name| {
        vec![Span::styled(
            format!(" {name} "),
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD),
        )]
    });
    let title = tr(strings::DYNAMIC_WORKFLOW_TITLE);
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
        return DynamicWorkflowOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow {
            selection,
            files,
            filter_editor,
        } => {
            let input = draw_select(
                frame,
                &SelectWorkflowSpec {
                    area: body,
                    flow,
                    selection,
                    files,
                    filter_editor,
                    dragging,
                },
                theme,
                hit_map,
            );
            DynamicWorkflowOverlayRender {
                input,
                screen: metrics,
            }
        }
        DynamicWorkflowStage::EnterArguments { file, editor } => {
            let input = draw_arguments(
                frame,
                &args::ArgumentsDrawSpec {
                    area: body,
                    flow,
                    name: &file.name,
                    editor,
                },
                theme,
                hit_map,
            );
            DynamicWorkflowOverlayRender {
                input,
                screen: metrics,
            }
        }
    }
}

fn hint_pairs(flow: &DynamicWorkflowFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } => {
            let mut hints = vec![("↑↓", tr(strings::HINT_CHOOSE))];
            if !selection.is_empty() {
                hints.push(("enter", tr(strings::HINT_SELECT)));
            }
            hints.push(("esc", tr(strings::HINT_CLOSE)));
            hints
        }
        DynamicWorkflowStage::EnterArguments { .. } => vec![
            ("enter", tr(strings::HINT_RUN)),
            ("esc", tr(strings::HINT_BACK)),
        ],
    }
}
