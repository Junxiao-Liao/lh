use lh_core::api::dynamic_workflows::{DynamicWorkflowRunDetails, DynamicWorkflowRunState};
use ratatui::{
    style::{Modifier, Style},
    text::Line,
};

use super::strings;
use crate::{
    approval::visible_text,
    theme::Theme,
    ui::{local_time, on_one_line, tr, tr_replace, wrap_line},
};

pub fn run_text_breadcrumbs(run: &DynamicWorkflowRunDetails) -> [String; 2] {
    [
        tr(strings::DYNAMIC_WORKFLOW_TITLE),
        on_one_line(&run.overview.name),
    ]
}

pub fn run_text_lines(
    run: &DynamicWorkflowRunDetails,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let result_title = if run.overview.state == DynamicWorkflowRunState::Failed {
        strings::ERROR
    } else {
        strings::RESULT
    };
    let arguments = has_arguments(&run.arguments).then_some(run.arguments.as_str());
    let script_title = script_correction(run).unwrap_or_else(|| tr(strings::SCRIPT));
    let sections = [
        (tr(result_title), run.result.as_deref()),
        (tr(strings::SCRIPT_ARGUMENTS), arguments),
        (script_title, Some(run.script.as_str())),
    ];
    let mut lines = Vec::new();
    for (title, text) in sections {
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            continue;
        };
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(
            title,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ));
        lines.extend(
            visible_text(text)
                .lines()
                .flat_map(|line| wrap_line(line, width))
                .map(|line| Line::styled(line, Style::default().fg(theme.text))),
        );
    }
    lines
}

pub(super) fn script_correction(run: &DynamicWorkflowRunDetails) -> Option<String> {
    run.script_changed_at.map(|changed_at| {
        tr_replace(
            strings::SCRIPT_CORRECTED,
            &[("%{time}", &local_time(changed_at.0))],
        )
    })
}

pub fn has_arguments(arguments: &str) -> bool {
    !matches!(arguments, "" | "null" | "{}")
}
