use lh_core::api::dynamic_workflows::{
    DynamicWorkflowAgent, DynamicWorkflowAgentState, DynamicWorkflowPhase,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    progress::{SEPARATOR, WorkflowProgress},
    run_state::{
        agent_state_color, agent_state_glyph, agent_state_or_time, run_state_color,
        run_state_glyph, run_state_name,
    },
    run_text::script_correction,
    run_view::RunView,
    save_form::SaveStep,
    strings,
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone,
        ScrollbarZone, display_width, draw_inline_field, draw_muted_lines, draw_notice,
        fill_focused_row, format_tokens, glyphs, on_one_line, render_section_box, split_top, tr,
        truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
        wrap_metadata,
    },
};

const INPUT_HEIGHT: u16 = 3;
const MOST_ABOUT_LINES: usize = 4;
const LONGEST_ABOUT_TEXT: usize = 2_000;
const COLUMN_GAP: &str = "  ";
const AGENT_INDENT: &str = "  ";
const NARROW_WIDTH: usize = 64;

pub(super) struct RunDrawSpec<'a> {
    pub run: &'a RunView,
    pub tick: u64,
    pub dragging: bool,
}

pub(super) fn draw_run(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &RunDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let run = spec.run;
    let (input, area) = match &run.save_form {
        Some(form) => {
            let placeholder = tr(strings::DESCRIBE_PLACEHOLDER);
            let (title, placeholder) = match form.step() {
                SaveStep::Name => (strings::SAVE_NAME, None),
                SaveStep::Description => (strings::DESCRIBE, Some(placeholder.as_str())),
            };
            let (field, rest) = split_top(area, INPUT_HEIGHT);
            let field = InlineFieldSpec {
                area: field,
                title: &tr(title),
                prefix: glyphs::EMPTY_GUTTER,
                placeholder,
                editor: form.editor(),
                masked: false,
            };
            (draw_inline_field(frame, field, theme, hit_map), rest)
        }
        None => (None, area),
    };
    let notice = run
        .notice
        .as_ref()
        .map(|(text, tone)| (text.as_str(), *tone));
    let area = draw_notice(frame, area, notice, theme, hit_map);
    let about_width = usize::from(area.width).saturating_sub(display_width(glyphs::EMPTY_GUTTER));
    let columns = AgentColumns::of(run, usize::from(area.width).saturating_sub(3));
    let about = about_selected(run, &columns, about_width.max(1));
    let about_rows = (MOST_ABOUT_LINES as u16).min(area.height / 3);
    let (list, about_area) = split_top(area, area.height - about_rows);
    draw_rows(frame, list, spec, &columns, theme, hit_map);
    draw_muted_lines(frame, about_area, about, theme);
    hit_map.push_selection_region(about_area);
    input
}

fn draw_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &RunDrawSpec<'_>,
    columns: &AgentColumns,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let run = spec.run;
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: None,
            badge: None,
            focused: run.save_form.is_none(),
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    let width = usize::from(inner.width);
    let selected = run.selected_position();
    let mut window = LineWindow::new(Vec::new());
    let add_row = |window: &mut LineWindow, position: usize, spans: Vec<Span<'static>>| {
        let line = window.lines.len();
        window.lines.push(row_line(
            spans,
            position == selected && run.save_form.is_none(),
            width,
            theme,
        ));
        window.hits.push(ViewportHit {
            line,
            start_col: 0,
            end_col: width,
            target: HitTarget::DynamicWorkflowRow(position),
        });
        if position == selected {
            window.follow_line = Some(line);
        }
    };
    add_row(&mut window, 0, run_spans(run, spec.tick, width, theme));
    let mut position = 0;
    for phase in &run.details.phases {
        if let Some(name) = phase.name.as_deref().filter(|name| !name.is_empty()) {
            window.lines.push(phase_line(name, phase, width, theme));
        }
        for agent in &phase.agents {
            position += 1;
            let spans = columns.spans(agent, spec.tick, theme);
            add_row(&mut window, position, spans);
        }
    }
    if run.scroll.is_some() {
        window.follow_line = None;
    }
    draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll: run.scroll,
            scroll_zone: ScrollZone::OverlayList,
            scrollbar_zone: ScrollbarZone::OverlayList,
            dragging: spec.dragging,
        },
        hit_map,
        theme,
    );
}

fn row_line(
    mut spans: Vec<Span<'static>>,
    is_selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gutter = if is_selected {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    spans.insert(0, Span::styled(gutter, bold().fg(theme.accent)));
    Line::from(if is_selected {
        fill_focused_row(spans, width, theme)
    } else {
        spans
    })
}

fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

fn run_spans(run: &RunView, tick: u64, width: usize, theme: &Theme) -> Vec<Span<'static>> {
    let state = run.details.overview.state;
    let color = Style::default().fg(run_state_color(state, theme));
    let state_name = run_state_name(state);
    let progress = format!(
        "{SEPARATOR}{}",
        WorkflowProgress::from(&run.details.overview).text()
    );
    let used = display_width(glyphs::EMPTY_GUTTER) + 2 + display_width(&state_name) + 1;
    vec![
        Span::styled(
            format!("{} ", run_state_glyph(state, tick)),
            color.add_modifier(Modifier::BOLD),
        ),
        Span::styled(state_name, color.add_modifier(Modifier::BOLD)),
        Span::styled(
            truncate_ellipsis(&progress, width.saturating_sub(used).max(1)),
            Style::default().fg(theme.text),
        ),
    ]
}

fn phase_line(
    name: &str,
    phase: &DynamicWorkflowPhase,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let ended = phase
        .agents
        .iter()
        .filter(|agent| !agent.summary.state.is_active())
        .count();
    let count = format!("{COLUMN_GAP}{ended}/{}", phase.agents.len());
    let used = display_width(glyphs::EMPTY_GUTTER) + display_width(&count) + 1;
    let name = truncate_ellipsis(&on_one_line(name), width.saturating_sub(used).max(1));
    Line::from(vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(name, bold().fg(theme.text_strong)),
        Span::styled(count, Style::default().fg(theme.text_muted)),
    ])
}

struct AgentColumns {
    label: usize,
    agent: usize,
    tokens: usize,
    state: usize,
}

impl AgentColumns {
    fn of(run: &RunView, width: usize) -> Self {
        let longest = |text: fn(&DynamicWorkflowAgent) -> String| {
            run.agents()
                .map(|agent| display_width(&text(agent)))
                .max()
                .unwrap_or(0)
        };
        let agent = if width < NARROW_WIDTH {
            0
        } else {
            longest(|agent| agent.summary.agent.clone())
        };
        let (tokens, state) = (longest(tokens_text), longest(agent_state_or_time));
        let gaps = [agent, tokens, state]
            .into_iter()
            .filter(|column| *column > 0)
            .count()
            * COLUMN_GAP.len();
        let fixed = display_width(glyphs::EMPTY_GUTTER) + AGENT_INDENT.len() + 2;
        Self {
            label: width
                .saturating_sub(fixed + agent + tokens + state + gaps)
                .max(1),
            agent,
            tokens,
            state,
        }
    }

    fn spans(&self, agent: &DynamicWorkflowAgent, tick: u64, theme: &Theme) -> Vec<Span<'static>> {
        let state = agent.summary.state;
        let color = Style::default().fg(agent_state_color(state, theme));
        let label = truncate_ellipsis(&on_one_line(&agent.summary.label), self.label);
        let padding = " ".repeat(self.label.saturating_sub(display_width(&label)));
        let muted = Style::default().fg(theme.text_muted);
        let state_style = if state == DynamicWorkflowAgentState::Completed {
            muted
        } else {
            color
        };
        [
            Span::raw(AGENT_INDENT),
            Span::styled(
                format!("{} ", agent_state_glyph(state, tick)),
                color.add_modifier(Modifier::BOLD),
            ),
            Span::styled(label + &padding, Style::default().fg(theme.text)),
        ]
        .into_iter()
        .chain(right_aligned(&agent.summary.agent, self.agent, muted))
        .chain(right_aligned(&tokens_text(agent), self.tokens, muted))
        .chain(right_aligned(
            &agent_state_or_time(agent),
            self.state,
            state_style,
        ))
        .collect()
    }
}

fn right_aligned(text: &str, width: usize, style: Style) -> Option<Span<'static>> {
    let padding = " ".repeat(width.saturating_sub(display_width(text)));
    (width > 0).then(|| Span::styled(format!("{COLUMN_GAP}{padding}{text}"), style))
}

fn tokens_text(agent: &DynamicWorkflowAgent) -> String {
    agent.summary.tokens.map_or_default(format_tokens)
}

fn about_selected(run: &RunView, columns: &AgentColumns, width: usize) -> Vec<String> {
    let texts: Vec<String> = match run.selected_agent() {
        Some(agent) => {
            let label = on_one_line(&agent.summary.label);
            let state = agent.summary.state;
            let has_report = !state.is_active() && state != DynamicWorkflowAgentState::Completed;
            let what = std::iter::once(agent.summary.agent.as_str())
                .chain(agent.summary.model.as_deref())
                .collect::<Vec<_>>()
                .join(SEPARATOR);
            let report = agent.report.as_deref().filter(|_| has_report);
            (display_width(&label) > columns.label)
                .then_some(label)
                .into_iter()
                .chain([what])
                .chain(report.map(beginning))
                .collect()
        }
        None => script_correction(&run.details)
            .into_iter()
            .chain(run.details.result.as_deref().map(beginning))
            .collect(),
    };
    texts
        .iter()
        .flat_map(|text| wrap_metadata(text, width))
        .collect()
}

fn beginning(text: &str) -> String {
    on_one_line(&text.chars().take(LONGEST_ABOUT_TEXT).collect::<String>())
}
