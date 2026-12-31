use lh_core::api::session::{
    ChildDisposition, ChildSummary, TaskDisposition, TaskState, TaskSummary,
};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::status_color;
use crate::{
    dynamic_workflows::RunningWorkflow,
    tasks::DockItem,
    theme::Theme,
    transcript::display_width,
    ui::{
        fill_focused_row,
        glyphs::{
            BACKGROUND, EMPTY_GUTTER, FAIL, FOCUS_GUTTER, INFO, INTERRUPTED, OK, QUEUED, spinner,
        },
        on_one_line, truncate_ellipsis,
    },
};

const GLYPH_WIDTH: usize = 2;
const COLUMN_GAP: &str = "  ";

pub(super) struct TaskRow {
    state: TaskState,
    state_label: String,
    tag: String,
    label: String,
    failure_reason: Option<String>,
    background: bool,
}

pub(super) struct TaskRowView {
    pub(super) selected: bool,
    pub(super) width: usize,
    pub(super) tick: u64,
}

impl From<&DockItem<'_>> for TaskRow {
    fn from(item: &DockItem<'_>) -> Self {
        match item {
            DockItem::Workflow(run) => Self::from(*run),
            DockItem::Command(command) => Self::from(*command),
            DockItem::Subagent(child) => Self::from(*child),
        }
    }
}

impl From<&RunningWorkflow> for TaskRow {
    fn from(run: &RunningWorkflow) -> Self {
        Self {
            state: TaskState::Running,
            state_label: run.progress().text(),
            tag: String::new(),
            label: run.name_and_phase(),
            failure_reason: None,
            background: false,
        }
    }
}

impl From<&TaskSummary> for TaskRow {
    fn from(task: &TaskSummary) -> Self {
        Self {
            state: task.state,
            state_label: task.state.as_str().to_owned(),
            tag: String::new(),
            label: on_one_line(&task.label),
            failure_reason: None,
            background: matches!(task.disposition, TaskDisposition::Background),
        }
    }
}

impl From<&ChildSummary> for TaskRow {
    fn from(child: &ChildSummary) -> Self {
        let attempt = if child.attempt > 1 {
            format!(" #{}", child.attempt)
        } else {
            String::new()
        };
        Self {
            state: child.state,
            state_label: child.state.as_str().to_owned(),
            tag: format!("{}{attempt}{COLUMN_GAP}", child.agent),
            label: on_one_line(&child.label),
            failure_reason: child
                .failure_reason
                .as_deref()
                .map(str::trim)
                .filter(|reason| !reason.is_empty())
                .map(str::to_owned),
            background: matches!(child.disposition, ChildDisposition::Background),
        }
    }
}

impl TaskRow {
    pub(super) fn state(&self) -> TaskState {
        self.state
    }

    fn label_width(&self, width: usize) -> usize {
        let fixed = display_width(FOCUS_GUTTER)
            + GLYPH_WIDTH
            + display_width(&self.tag)
            + COLUMN_GAP.len()
            + display_width(&self.state_label);
        width.saturating_sub(fixed).max(1)
    }

    pub(super) fn text_the_row_cannot_show(&self, width: usize) -> String {
        let is_cut = display_width(&self.label) > self.label_width(width);
        is_cut
            .then_some(self.label.as_str())
            .into_iter()
            .chain(self.failure_reason.as_deref())
            .collect::<Vec<_>>()
            .join(" — ")
    }

    pub(super) fn render(&self, view: &TaskRowView, theme: &Theme) -> Line<'static> {
        let color = status_color(self.state, theme);
        let glyph = status_glyph(self.state, view.tick, self.background);
        let (marker, label_style) = if view.selected {
            let strong = Style::default().fg(theme.text_strong);
            (
                Span::styled(
                    FOCUS_GUTTER,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                strong.add_modifier(Modifier::BOLD),
            )
        } else {
            (Span::raw(EMPTY_GUTTER), Style::default().fg(theme.text))
        };
        let spans = vec![
            marker,
            Span::styled(
                format!("{glyph} "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(self.tag.clone(), Style::default().fg(theme.text_faint)),
            Span::styled(
                truncate_ellipsis(&self.label, self.label_width(view.width)),
                label_style,
            ),
            Span::raw(COLUMN_GAP),
            Span::styled(self.state_label.clone(), Style::default().fg(color)),
        ];
        Line::from(if view.selected {
            fill_focused_row(spans, view.width, theme)
        } else {
            spans
        })
    }
}

fn status_glyph(state: TaskState, tick: u64, background: bool) -> &'static str {
    match state {
        TaskState::Running if background => BACKGROUND,
        TaskState::Running => spinner(tick),
        TaskState::Queued => QUEUED,
        TaskState::Completed => OK,
        TaskState::Failed => FAIL,
        TaskState::Interrupted => INTERRUPTED,
        TaskState::Unknown => INFO,
    }
}
