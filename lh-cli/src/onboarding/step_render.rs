use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    catalog::{OnboardingStatus, edit_modes, ordered_extension_groups, permission_modes},
    steps::{OnboardingFlow, OnboardingStep, SetupFocus},
};
use crate::{
    theme::Theme,
    ui::{
        KvRow, display_width, glyphs, render_kv_row, render_section_header,
        render_segmented_with_hits,
    },
};

pub(crate) type SegmentedHitLines = Vec<(usize, usize, usize, usize)>;
pub(crate) type StepContentRender = (Vec<Line<'static>>, Option<(usize, usize)>, SegmentedHitLines);
type SubagentStepRender = (Vec<Line<'static>>, SegmentedHitLines);

pub(crate) fn render_step_content(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    width: usize,
    theme: &Theme,
) -> StepContentRender {
    let mut lines = Vec::new();
    let content_focused = flow.focus == SetupFocus::Content;
    let cursor = None;
    let mut segmented_hits = Vec::new();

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
        OnboardingStep::Model => {}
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
            let (subagent_lines, subagent_hits) =
                render_subagents_step(flow, status, content_focused, width, theme);
            let offset = lines.len();
            segmented_hits.extend(
                subagent_hits
                    .into_iter()
                    .map(|(line, start, end, index)| (offset + line, start, end, index)),
            );
            lines.extend(subagent_lines);
        }
        OnboardingStep::Extensions => {
            lines.extend(render_extensions_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
    }

    (lines, cursor, segmented_hits)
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
        let connected_text = rust_i18n::t!(super::strings::PROVIDER_CONNECTED).to_string();
        let not_connected_text = rust_i18n::t!(super::strings::PROVIDER_NOT_CONNECTED).to_string();
        let value = if is_connected {
            connected_text.as_str()
        } else {
            not_connected_text.as_str()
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
            label: rust_i18n::t!(super::strings::ADD_CUSTOM_PROVIDER).as_ref(),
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
        .map(|(idx, (mode, _, desc))| {
            let is_active = status.permission_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            let description = rust_i18n::t!(*desc).to_string();
            let active_text = rust_i18n::t!("onboarding.active").to_string();
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: &description,
                    meta: if is_active { active_text.as_str() } else { "" },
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
        .map(|(idx, (mode, _, desc))| {
            let is_active = status.edit_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            let description = rust_i18n::t!(*desc).to_string();
            let active_text = rust_i18n::t!("onboarding.active").to_string();
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: &description,
                    meta: if is_active { active_text.as_str() } else { "" },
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
) -> SubagentStepRender {
    let mut lines = Vec::new();
    let mut backend_hits = Vec::new();
    let general_val = if status.subagent_general_enabled {
        format!("{}  {}", glyphs::ON, rust_i18n::t!("onboarding.on"))
    } else {
        format!("{}  {}", glyphs::OFF, rust_i18n::t!("onboarding.off"))
    };
    lines.push(render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::GENERAL_SUBAGENT).as_ref(),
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

    let has_enabled_acp = status.acp_agents.iter().any(|agent| agent.enabled);
    if has_enabled_acp {
        let built_in_label = rust_i18n::t!("onboarding.built_in").to_string();
        let mut backend_options: Vec<&str> = vec![built_in_label.as_str()];
        for agent in status.acp_agents {
            if agent.enabled {
                backend_options.push(agent.name.as_str());
            }
        }
        let selected_backend =
            if status.subagent_runner.is_empty() || status.subagent_runner == "lh" {
                0
            } else {
                status
                    .acp_agents
                    .iter()
                    .filter(|agent| agent.enabled)
                    .position(|agent| agent.name == status.subagent_runner)
                    .map(|position| position + 1)
                    .unwrap_or(0)
            };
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
                format!("{:<20}", rust_i18n::t!(super::strings::BACKEND)),
                if backend_focused {
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text)
                },
            ),
        ];
        let segmented =
            render_segmented_with_hits(&backend_options, selected_backend, backend_focused, theme);
        backend_hits = segmented
            .ranges
            .iter()
            .map(|(start, end, index)| (1usize, start + 22, end + 22, *index))
            .collect();
        backend_spans.extend(segmented.spans);
        lines.push(Line::from(backend_spans));
    }

    lines.push(Line::default());
    lines.push(render_section_header(
        rust_i18n::t!(super::strings::AGENTS_ACP_HEADING).as_ref(),
        theme,
    ));
    if status.acp_agents.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                "{}{}",
                glyphs::EMPTY_GUTTER,
                rust_i18n::t!(super::strings::NONE_INSTALLED)
            ),
            Style::default().fg(theme.text_faint),
        )));
    } else {
        for (idx, agent) in status.acp_agents.iter().enumerate() {
            let row_idx = if has_enabled_acp { 2 + idx } else { 1 + idx };
            let is_focused = content_focused && flow.content_index == row_idx;
            let glyph = if agent.enabled {
                glyphs::ON
            } else {
                glyphs::OFF
            };
            let label = format!("{glyph} {}", agent.name);
            let meta = match &agent.found_path {
                Some(path) => {
                    rust_i18n::t!("onboarding.found_path", path = path.as_str()).to_string()
                }
                None if agent.enabled => rust_i18n::t!("onboarding.not_found_bang").to_string(),
                None => rust_i18n::t!("onboarding.not_found").to_string(),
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
            {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }
    let add_row = if has_enabled_acp {
        2 + status.acp_agents.len()
    } else {
        1 + status.acp_agents.len()
    };
    let add_focused = content_focused && flow.content_index == add_row;
    lines.push(render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::ADD_EXTERNAL_AGENT).as_ref(),
            value: rust_i18n::t!(super::strings::ADD_EXTERNAL_AGENT_DETAIL).as_ref(),
            meta: "",
            inherited: false,
            focused: add_focused,
            muted_value: false,
            prefix: None,
        },
        28,
        width,
        theme,
    ));
    (lines, backend_hits)
}

fn render_extensions_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if status.extensions.is_empty() {
        return vec![Line::from(Span::styled(
            format!(
                "{}{}",
                glyphs::EMPTY_GUTTER,
                rust_i18n::t!(super::strings::EMPTY_EXTENSIONS)
            ),
            Style::default().fg(theme.text_faint),
        ))];
    }

    let ordered = ordered_extension_groups(status.extensions);
    let label_width = status
        .extensions
        .iter()
        .map(|ext| display_width(&ext.name) + 4)
        .max()
        .unwrap_or(16)
        .clamp(16, 22);

    let mut lines = Vec::new();
    let mut row_idx = 0usize;

    for (sec_idx, (header, group)) in ordered.into_iter().enumerate() {
        if sec_idx > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header(rust_i18n::t!(header).as_ref(), theme));
        for ext in group {
            let is_focused = content_focused && flow.content_index == row_idx;
            row_idx += 1;

            let (glyph, desc, meta, warn) = if let Some(acp) = &ext.acp_agent {
                let g = if acp.enabled { glyphs::ON } else { glyphs::OFF };
                let m = match &acp.found_path {
                    Some(path) => {
                        rust_i18n::t!("onboarding.found_path", path = path.as_str()).to_string()
                    }
                    None if acp.enabled => rust_i18n::t!("onboarding.not_found_bang").to_string(),
                    None => rust_i18n::t!("onboarding.not_found").to_string(),
                };
                (
                    g,
                    acp.description.clone(),
                    m,
                    acp.enabled && acp.found_path.is_none(),
                )
            } else {
                (
                    "",
                    ext.description.clone().unwrap_or_else(|| {
                        rust_i18n::t!(super::strings::EXTENSION_FALLBACK).to_string()
                    }),
                    ext.source_label.clone(),
                    false,
                )
            };
            let label = if glyph.is_empty() {
                ext.name.clone()
            } else {
                format!("{glyph} {}", ext.name)
            };
            let mut line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: &desc,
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
            if warn && let Some(last) = line.spans.last_mut() {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }

    lines
}
