use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::steps::{OnboardingFlow, OnboardingStep, SetupFocus, StepStatus};
use crate::{
    config::{AcpAgentSummary, ExtensionSummary},
    models::{effort_label, render_model_effort_body, short_model_name},
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, KvRow, ScreenFrame, glyphs, render_callout, render_kv_row,
        render_nav_bar, render_screen, render_section_header, render_segmented, truncate_ellipsis,
    },
};

const RAIL_WIDTH: usize = 20;
const SPLIT_GAP: usize = 2;

pub struct OnboardingStatus<'a> {
    pub connected_providers: Vec<&'a str>,
    pub available_providers: Vec<&'a str>,
    pub active_model: &'a str,
    pub thinking: f64,
    pub permission_mode: &'a str,
    pub reviewer_model: Option<&'a str>,
    pub edit_mode: &'a str,
    pub edit_apply_model: Option<&'a str>,
    pub subagent_general_enabled: bool,
    pub subagent_runner: &'a str,
    pub acp_agents: &'a [AcpAgentSummary],
    pub extensions: &'a [ExtensionSummary],
}

pub fn permission_modes() -> &'static [(&'static str, &'static str, &'static str)] {
    #[cfg(feature = "bundled")]
    {
        &[
            (
                "manual",
                "asks before every mutation",
                "Manual prompts before every file edit, command, or external network request.",
            ),
            (
                "allow_edits",
                "auto-allows file edits",
                "Allow edits automatically applies workspace file edits while still asking for shell commands.",
            ),
            (
                "auto",
                "reviewer checks risky calls",
                "Auto delegates safety review of shell commands and external calls to your configured Reviewer model.",
            ),
            (
                "more_auto",
                "sandboxed auto mode",
                "More auto executes workspace commands inside the bundled sandbox with minimal prompts.",
            ),
            (
                "yolo",
                "runs unchecked without prompts",
                "Warning: yolo runs every command and file mutation without confirmation or safety review.",
            ),
        ]
    }
    #[cfg(not(feature = "bundled"))]
    {
        &[
            (
                "manual",
                "asks before every mutation",
                "Manual prompts before every file edit, command, or external network request.",
            ),
            (
                "allow_edits",
                "auto-allows file edits",
                "Allow edits automatically applies workspace file edits while still asking for shell commands.",
            ),
            (
                "auto",
                "reviewer checks risky calls",
                "Auto delegates safety review of shell commands and external calls to your configured Reviewer model.",
            ),
            (
                "yolo",
                "runs unchecked without prompts",
                "Warning: yolo runs every command and file mutation without confirmation or safety review.",
            ),
        ]
    }
}

pub fn edit_modes() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        (
            "exact",
            "full verbatim match",
            "Exact replaces matched text verbatim; most predictable on clean files.",
        ),
        (
            "hashline",
            "line-hash anchored",
            "Hashline anchors edits to line hashes so large files stay reliable with shorter context.",
        ),
        (
            "search_replace",
            "search/replace blocks",
            "Search/replace applies targeted diff-style blocks without rewriting unchanged regions.",
        ),
        (
            "patch",
            "unified diff patches",
            "Patch applies multi-hunk unified diffs in one tool call.",
        ),
        (
            "lazy",
            "fast apply model merges edits",
            "Lazy delegates partial edit merging to your Edit apply model (configure in Config › Models).",
        ),
    ]
}

pub fn draw_onboarding_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    theme: &Theme,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let is_split = area.width >= 100;

    let breadcrumbs: Vec<&str> = if is_split {
        vec!["lh", "setup"]
    } else {
        vec!["lh", "setup", flow.current.label()]
    };
    let step_chip = format!("{} of {}", flow.current.number(), OnboardingStep::ALL.len());
    let right_chips = vec![Span::styled(
        step_chip,
        Style::default().fg(theme.text_muted),
    )];

    let callout_owned = build_step_callout(flow, status);
    let callout_ref = callout_owned.as_ref().map(|(tone, title, body)| Callout {
        tone: *tone,
        title: title.as_deref(),
        body: body.as_str(),
    });
    let callout_rows = callout_ref
        .as_ref()
        .map(|c| render_callout(c, width, theme).len() + 1)
        .unwrap_or(0);
    let middle_height = (area.height as usize).saturating_sub(4);
    let body_budget = middle_height.saturating_sub(callout_rows).max(4);

    let (body, cursor) = if is_split {
        let right_width = width.saturating_sub(RAIL_WIDTH + SPLIT_GAP).max(20);
        let rail_lines = render_step_rail(flow, theme);
        let (right_lines, rel_cursor) =
            render_step_content(flow, status, right_width, body_budget, theme);
        let merged = merge_panes(&rail_lines, &right_lines, RAIL_WIDTH, SPLIT_GAP);
        let mapped_cursor = rel_cursor.map(|(line_idx, prefix_cols)| {
            (
                area.y + 2 + line_idx as u16,
                area.x + (RAIL_WIDTH + SPLIT_GAP) as u16,
                prefix_cols,
            )
        });
        (merged, mapped_cursor)
    } else {
        let (lines, rel_cursor) = render_step_content(flow, status, width, body_budget, theme);
        let mapped_cursor = rel_cursor
            .map(|(line_idx, prefix_cols)| (area.y + 2 + line_idx as u16, area.x, prefix_cols));
        (lines, mapped_cursor)
    };

    let has_provider = !status.connected_providers.is_empty();
    let has_model = !status.active_model.is_empty() && status.active_model != "no model";
    let nav_spec = flow.nav_spec(has_provider, has_model);
    let bottom_line = render_nav_bar(&nav_spec, width, theme);

    render_screen(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips,
            body,
            callout: callout_ref,
            bottom_line,
            scroll: 0,
        },
        theme,
    );

    cursor
}

fn render_step_rail(flow: &OnboardingFlow, theme: &Theme) -> Vec<Line<'static>> {
    OnboardingStep::ALL
        .iter()
        .map(|&step| {
            let status = flow.status_of(step);
            let (glyph, glyph_style, label_style) = match status {
                StepStatus::Done => (
                    glyphs::OK,
                    Style::default()
                        .fg(theme.success)
                        .add_modifier(Modifier::BOLD),
                    Style::default().fg(theme.text),
                ),
                StepStatus::Current => (
                    glyphs::FOCUS,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
                StepStatus::Upcoming => (
                    glyphs::OFF,
                    Style::default().fg(theme.text_faint),
                    Style::default().fg(theme.text_faint),
                ),
                StepStatus::Skipped => (
                    glyphs::SKIP,
                    Style::default().fg(theme.text_faint),
                    Style::default().fg(theme.text_faint),
                ),
            };
            let label = truncate_ellipsis(step.label(), RAIL_WIDTH.saturating_sub(4));
            Line::from(vec![
                Span::raw(" "),
                Span::styled(format!("{glyph} "), glyph_style),
                Span::styled(label, label_style),
            ])
        })
        .collect()
}

fn render_step_content(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    width: usize,
    budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = vec![render_step_header(flow.current, width, theme), Line::default()];
    let content_focused = flow.focus == SetupFocus::Content;
    let remaining_budget = budget.saturating_sub(lines.len()).max(3);
    let mut cursor = None;

    match flow.current {
        OnboardingStep::Provider => {
            lines.extend(render_provider_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Model => {
            if let Some(picker) = &flow.model_picker {
                let header_len = lines.len();
                let list_budget = remaining_budget.saturating_sub(4).max(3);
                let (picker_lines, rel_cursor) =
                    render_model_effort_body(picker, width, list_budget, theme);
                lines.extend(picker_lines);
                cursor = rel_cursor.map(|(line_idx, col)| (header_len + line_idx, col));
            } else {
                let current = if status.active_model.is_empty() || status.active_model == "no model"
                {
                    "(unset)".to_owned()
                } else {
                    status.active_model.to_owned()
                };
                lines.push(render_kv_row(
                    &KvRow {
                        label: "Primary model",
                        value: &current,
                        meta: "loading catalog",
                        inherited: false,
                        focused: content_focused,
                        muted_value: current == "(unset)",
                        prefix: None,
                    },
                    18,
                    width,
                    theme,
                ));
            }
        }
        OnboardingStep::Permissions => {
            lines.extend(render_permissions_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Editing => {
            lines.extend(render_editing_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Subagents => {
            lines.extend(render_subagents_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Extensions => {
            lines.extend(render_extensions_step(
                flow,
                status,
                content_focused,
                width,
                remaining_budget,
                theme,
            ));
        }
        OnboardingStep::Review => {
            lines.extend(render_review_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
    }

    (lines, cursor)
}

fn render_step_header(step: OnboardingStep, width: usize, theme: &Theme) -> Line<'static> {
    let title = step.label();
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            title,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if step.is_required() {
        let used = 2 + display_width(title);
        let chip = "required";
        let right_limit = width.saturating_sub(1);
        if used + 2 + display_width(chip) <= right_limit {
            let gap = right_limit - used - display_width(chip);
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(Span::styled(chip, Style::default().fg(theme.text_faint)));
        }
    }
    Line::from(spans)
}

fn render_provider_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let label_width = status
        .available_providers
        .iter()
        .map(|p| display_width(p) + 4)
        .max()
        .unwrap_or(14)
        .clamp(14, 22);

    for (idx, provider) in status.available_providers.iter().enumerate() {
        let is_connected = status.connected_providers.contains(provider);
        let is_focused = content_focused && flow.content_index == idx;
        let glyph = if is_connected {
            glyphs::ON
        } else {
            glyphs::OFF
        };
        let label = format!("{glyph} {provider}");
        let value = if is_connected {
            "connected"
        } else {
            "not connected"
        };
        let mut line = render_kv_row(
            &KvRow {
                label: &label,
                value,
                meta: "",
                inherited: false,
                focused: is_focused,
                muted_value: !is_connected,
                prefix: None,
            },
            label_width,
            width,
            theme,
        );
        if is_connected && line.spans.len() >= 2 {
            line.spans[1].style = Style::default().fg(theme.success);
        }
        lines.push(line);
    }

    let add_idx = status.available_providers.len();
    let add_focused = content_focused && flow.content_index == add_idx;
    lines.push(render_kv_row(
        &KvRow {
            label: "+ Add custom provider",
            value: "",
            meta: "",
            inherited: false,
            focused: add_focused,
            muted_value: false,
            prefix: None,
        },
        label_width,
        width,
        theme,
    ));
    lines
}

fn render_permissions_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let modes = permission_modes();
    let label_width = modes
        .iter()
        .map(|(name, _, _)| display_width(name) + 4)
        .max()
        .unwrap_or(14)
        .clamp(14, 22);

    modes
        .iter()
        .enumerate()
        .map(|(idx, (mode, summary, _))| {
            let is_active = status.permission_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: summary,
                    meta: if is_active { "active" } else { "" },
                    inherited: false,
                    focused: is_focused,
                    muted_value: !is_focused && !is_active,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            )
        })
        .collect()
}

fn render_editing_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let modes = edit_modes();
    let label_width = modes
        .iter()
        .map(|(name, _, _)| display_width(name) + 4)
        .max()
        .unwrap_or(16)
        .clamp(16, 22);

    modes
        .iter()
        .enumerate()
        .map(|(idx, (mode, summary, _))| {
            let is_active = status.edit_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: summary,
                    meta: if is_active { "active" } else { "" },
                    inherited: false,
                    focused: is_focused,
                    muted_value: !is_focused && !is_active,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            )
        })
        .collect()
}

fn render_subagents_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let general_val = if status.subagent_general_enabled {
        format!("{}  on", glyphs::ON)
    } else {
        format!("{}  off", glyphs::OFF)
    };
    lines.push(render_kv_row(
        &KvRow {
            label: "General subagent",
            value: &general_val,
            meta: "",
            inherited: false,
            focused: content_focused && flow.content_index == 0,
            muted_value: !status.subagent_general_enabled,
            prefix: None,
        },
        20,
        width,
        theme,
    ));

    let mut backend_options: Vec<&str> = vec!["built-in"];
    for agent in status.acp_agents {
        if agent.enabled {
            backend_options.push(agent.name.as_str());
        }
    }
    let active_backend = if status.subagent_runner.is_empty() || status.subagent_runner == "lh" {
        "built-in"
    } else {
        status.subagent_runner
    };
    let selected_backend = backend_options
        .iter()
        .position(|opt| *opt == active_backend)
        .unwrap_or(0);
    let backend_focused = content_focused && flow.content_index == 1;
    let mut backend_spans = vec![
        if backend_focused {
            Span::styled(
                glyphs::FOCUS_GUTTER,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(glyphs::EMPTY_GUTTER)
        },
        Span::styled(
            format!("{:<20}", "Backend"),
            if backend_focused {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            },
        ),
    ];
    backend_spans.extend(render_segmented(
        &backend_options,
        selected_backend,
        true,
        theme,
    ));
    lines.push(Line::from(backend_spans));

    lines.push(Line::default());
    lines.push(render_section_header("AGENTS · ACP (OFF BY DEFAULT)", theme));
    if status.acp_agents.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("{}none installed", glyphs::EMPTY_GUTTER),
            Style::default().fg(theme.text_faint),
        )));
    } else {
        for (idx, agent) in status.acp_agents.iter().enumerate() {
            let row_idx = 2 + idx;
            let is_focused = content_focused && flow.content_index == row_idx;
            let glyph = if agent.enabled {
                glyphs::ON
            } else {
                glyphs::OFF
            };
            let label = format!("{glyph} {}", agent.name);
            let meta = match &agent.found_path {
                Some(path) => format!("found {path}"),
                None if agent.enabled => "! not found".to_owned(),
                None => "not found".to_owned(),
            };
            let mut line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: &agent.description,
                    meta: &meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: false,
                    prefix: None,
                },
                14,
                width,
                theme,
            );
            if agent.enabled
                && agent.found_path.is_none()
                && let Some(last) = line.spans.last_mut()
                && last.content.contains("not found")
            {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }
    lines
}

fn render_extensions_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if status.extensions.is_empty() {
        return vec![Line::from(Span::styled(
            format!("{}No extensions installed yet.", glyphs::EMPTY_GUTTER),
            Style::default().fg(theme.text_faint),
        ))];
    }

    let providers: Vec<&ExtensionSummary> = status
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_some())
        .collect();
    let tools: Vec<&ExtensionSummary> = status
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && !ext.tools.is_empty())
        .collect();
    let acp: Vec<&ExtensionSummary> = status
        .extensions
        .iter()
        .filter(|ext| ext.acp_agent.is_some())
        .collect();
    let other: Vec<&ExtensionSummary> = status
        .extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && ext.tools.is_empty())
        .collect();

    let mut ordered: Vec<(&str, Vec<&ExtensionSummary>)> = Vec::new();
    if !providers.is_empty() {
        ordered.push(("PROVIDERS", providers));
    }
    if !tools.is_empty() {
        ordered.push(("TOOLS", tools));
    }
    if !acp.is_empty() {
        ordered.push(("AGENTS · ACP", acp));
    }
    if !other.is_empty() {
        ordered.push(("OTHER", other));
    }

    let label_width = status
        .extensions
        .iter()
        .map(|ext| display_width(&ext.name) + 4)
        .max()
        .unwrap_or(16)
        .clamp(16, 22);

    let mut lines = Vec::new();
    let mut row_idx = 0usize;
    let mut focused_line = 0usize;

    for (sec_idx, (header, group)) in ordered.into_iter().enumerate() {
        if sec_idx > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header(header, theme));
        for ext in group {
            let is_focused = content_focused && flow.content_index == row_idx;
            if is_focused {
                focused_line = lines.len();
            }
            row_idx += 1;

            let (glyph, desc, meta, warn) = if let Some(acp) = &ext.acp_agent {
                let g = if acp.enabled { glyphs::ON } else { glyphs::OFF };
                let m = match &acp.found_path {
                    Some(path) => format!("found {path}"),
                    None if acp.enabled => "! not found".to_owned(),
                    None => "not found".to_owned(),
                };
                (
                    g,
                    acp.description.as_str(),
                    m,
                    acp.enabled && acp.found_path.is_none(),
                )
            } else {
                (
                    glyphs::ON,
                    ext.description.as_deref().unwrap_or("extension"),
                    ext.source_label.clone(),
                    false,
                )
            };
            let label = format!("{glyph} {}", ext.name);
            let mut line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: desc,
                    meta: &meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: false,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            );
            if warn
                && let Some(last) = line.spans.last_mut()
                && last.content.contains("not found")
            {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }

    if lines.len() <= budget || budget == 0 {
        return lines;
    }
    let half = budget / 2;
    let start = focused_line
        .saturating_sub(half)
        .min(lines.len().saturating_sub(budget));
    lines.into_iter().skip(start).take(budget).collect()
}

fn render_review_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let connected = if status.connected_providers.is_empty() {
        "(none)".to_owned()
    } else {
        status.connected_providers.join(", ")
    };
    let model = if status.active_model.is_empty() || status.active_model == "no model" {
        "(unset)".to_owned()
    } else {
        format!(
            "{} · {}",
            short_model_name(status.active_model),
            effort_label(status.thinking)
        )
    };
    let runner = if status.subagent_runner.is_empty() || status.subagent_runner == "lh" {
        "built-in".to_owned()
    } else {
        status.subagent_runner.to_owned()
    };
    let subagents = format!(
        "general {} · backend {}",
        if status.subagent_general_enabled {
            "on"
        } else {
            "off"
        },
        runner
    );
    let enabled_acp = status.acp_agents.iter().filter(|a| a.enabled).count();
    let extensions = if enabled_acp == 0 {
        format!("{} installed", status.extensions.len())
    } else {
        format!("{} installed · {} ACP on", status.extensions.len(), enabled_acp)
    };

    let rows = [
        ("Provider", connected),
        ("Model", model),
        ("Permissions", status.permission_mode.to_owned()),
        ("Editing", status.edit_mode.to_owned()),
        ("Subagents", subagents),
        ("Extensions", extensions),
    ];

    rows.iter()
        .enumerate()
        .map(|(idx, (label, value))| {
            let is_focused = content_focused && flow.content_index == idx;
            let meta = if is_focused { "enter edit" } else { "" };
            render_kv_row(
                &KvRow {
                    label,
                    value,
                    meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: value == "(none)" || value == "(unset)",
                    prefix: None,
                },
                16,
                width,
                theme,
            )
        })
        .collect()
}

fn build_step_callout(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
) -> Option<(CalloutTone, Option<String>, String)> {
    if flow.confirm_quit {
        return Some((
            CalloutTone::Warning,
            Some("Quit setup?".to_owned()),
            "Provider or model setup is incomplete. Press esc again to quit setup, or any other key to stay."
                .to_owned(),
        ));
    }

    match flow.current {
        OnboardingStep::Permissions => {
            let modes = permission_modes();
            let (_, _, desc) = modes
                .get(flow.content_index)
                .copied()
                .unwrap_or(modes[0]);
            let tone = if modes.get(flow.content_index).is_some_and(|(m, _, _)| *m == "yolo") {
                CalloutTone::Warning
            } else {
                CalloutTone::Info
            };
            Some((tone, None, desc.to_owned()))
        }
        OnboardingStep::Editing => {
            let modes = edit_modes();
            let (_, _, desc) = modes
                .get(flow.content_index)
                .copied()
                .unwrap_or(modes[0]);
            Some((CalloutTone::Info, None, desc.to_owned()))
        }
        OnboardingStep::Subagents => {
            if flow.content_index == 1 {
                let disabled: Vec<&str> = status
                    .acp_agents
                    .iter()
                    .filter(|agent| !agent.enabled)
                    .map(|agent| agent.name.as_str())
                    .collect();
                if !disabled.is_empty() {
                    return Some((
                        CalloutTone::Info,
                        None,
                        format!(
                            "{} off — toggle them below to use as a subagent backend.",
                            disabled.join(", ")
                        ),
                    ));
                }
            }
            if flow.content_index >= 2
                && let Some(agent) = status.acp_agents.get(flow.content_index - 2)
                && agent.enabled
                && agent.found_path.is_none()
            {
                let hint = agent
                    .install_hint
                    .as_deref()
                    .unwrap_or("Install the binary on PATH.");
                return Some((
                    CalloutTone::Warning,
                    None,
                    format!(
                        "{} is enabled, but `{}` was not found on PATH. {hint}",
                        agent.name, agent.command
                    ),
                ));
            }
            Some((
                CalloutTone::Info,
                None,
                flow.current.description().to_owned(),
            ))
        }
        _ => Some((
            CalloutTone::Info,
            None,
            flow.current.description().to_owned(),
        )),
    }
}

fn merge_panes(
    left: &[Line<'static>],
    right: &[Line<'static>],
    left_width: usize,
    gap: usize,
) -> Vec<Line<'static>> {
    let rows = left.len().max(right.len());
    let mut out = Vec::with_capacity(rows);
    for idx in 0..rows {
        let mut spans = Vec::new();
        let mut left_used = 0usize;
        if let Some(left_line) = left.get(idx) {
            for span in &left_line.spans {
                left_used += display_width(span.content.as_ref());
                spans.push(span.clone());
            }
        }
        let pad = left_width.saturating_sub(left_used) + gap;
        spans.push(Span::raw(" ".repeat(pad)));
        if let Some(right_line) = right.get(idx) {
            spans.extend(right_line.spans.clone());
        }
        out.push(Line::from(spans));
    }
    out
}
