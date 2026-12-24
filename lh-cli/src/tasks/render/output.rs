use lh_core::api::session::TaskState;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::status_color;
use crate::{
    tasks::{
        output::TaskOutput,
        strings::{OUTPUT_COMMAND_TITLE, OUTPUT_EMPTY},
    },
    theme::Theme,
    ui::{PanelTone, box_lines},
};

pub fn output_lines(task: &TaskOutput, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let mut lines = render_metadata_box(task, width, inner_width, theme);
    if !task.command.trim().is_empty() {
        let command_style = Style::default().fg(theme.text);
        let command_body = task
            .command
            .lines()
            .flat_map(|line| crate::transcript::wrap_line(line, inner_width))
            .map(|wrapped| Line::from(Span::styled(wrapped, command_style)))
            .collect();
        lines.push(Line::default());
        lines.extend(box_lines(
            Some(t!(OUTPUT_COMMAND_TITLE).as_ref()),
            None,
            command_body,
            width,
            false,
            PanelTone::Default,
            theme,
        ));
    }
    lines.push(Line::default());
    lines.extend(render_output_box(task, width, inner_width, theme));
    lines
}

fn render_metadata_box(
    task: &TaskOutput,
    width: usize,
    inner_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let summary = &task.summary;
    let color = status_color(summary.state, theme);
    let label_line = summary.label.lines().next().unwrap_or("");
    let heading_spans = vec![
        Span::styled(
            label_line.to_owned(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            summary.task_id.as_str().to_owned(),
            Style::default().fg(theme.text_faint),
        ),
    ];
    let mut rows: Vec<Line<'static>> = crate::ui::wrap_spans(&heading_spans, inner_width)
        .into_iter()
        .map(Line::from)
        .collect();
    let state_label = if summary.state == TaskState::Running {
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
            .get(((crate::engine::now_ms().0 / 120) % 10) as usize)
            .copied()
            .unwrap_or("⠋");
        format!("{spinner} {}", summary.state.as_str())
    } else {
        summary.state.as_str().to_owned()
    };
    let mut details = vec![
        Span::styled(
            state_label,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            summary.disposition.as_str().to_owned(),
            Style::default().fg(theme.text_muted),
        ),
    ];
    if let Some(exit_code) = summary.exit_code {
        details.push(Span::raw("  "));
        details.push(Span::styled(
            t!("tasks.exit_code", code = exit_code).to_string(),
            Style::default().fg(theme.text_muted),
        ));
    }
    if let Some(duration_ms) = task.duration_ms(crate::engine::now_ms()) {
        details.push(Span::raw("  "));
        details.push(Span::styled(
            t!(
                "tasks.output_duration",
                duration = format_duration_ms(duration_ms)
            )
            .to_string(),
            Style::default().fg(theme.text_faint),
        ));
    }
    rows.push(Line::from(details));
    box_lines(
        Some(t!("tasks.output_box_title").as_ref()),
        None,
        rows,
        width,
        false,
        PanelTone::Default,
        theme,
    )
}

fn render_output_box(
    task: &TaskOutput,
    width: usize,
    inner_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut body = Vec::new();
    match task.output.as_deref().filter(|text| !text.is_empty()) {
        Some(text) => {
            let body_style = Style::default().fg(theme.text);
            for line in text.lines() {
                for wrapped in crate::transcript::wrap_line(line, inner_width) {
                    body.push(Line::from(Span::styled(wrapped, body_style)));
                }
            }
        }
        None => body.push(Line::from(Span::styled(
            t!(OUTPUT_EMPTY).to_string(),
            Style::default().fg(theme.text_muted),
        ))),
    }
    box_lines(
        Some(t!("tasks.output_body_title").as_ref()),
        None,
        body,
        width,
        false,
        PanelTone::Default,
        theme,
    )
}

fn format_duration_ms(duration_ms: u64) -> String {
    if duration_ms < 1000 {
        format!("{duration_ms}ms")
    } else if duration_ms < 60_000 {
        format!("{:.1}s", duration_ms as f64 / 1000.0)
    } else {
        format!(
            "{}m {:02}s",
            duration_ms / 60_000,
            (duration_ms / 1000) % 60
        )
    }
}
