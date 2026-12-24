use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    catalog::{OnboardingStatus, edit_modes, ordered_extension_groups, permission_modes},
    steps::{OnboardingFlow, OnboardingStep, SetupFocus},
};
use crate::{
    theme::Theme,
    ui::{KvRow, display_width, glyphs, render_kv_row, render_section_header},
};

pub(crate) type StepContentRender = (Vec<Line<'static>>, Option<(usize, usize)>);

pub(crate) fn render_step_content(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    width: usize,
    theme: &Theme,
) -> StepContentRender {
    let mut lines = Vec::new();
    let content_focused = flow.focus == SetupFocus::Content;
    let cursor = None;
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
                theme,
            ));
        }
    }

    (lines, cursor)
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
                warning: false,
                prefix: None,
            },
            label_width,
            width,
            theme,
        );
        if is_connected && let Some(span) = line.spans.get_mut(1) {
            span.style = Style::default().fg(theme.success);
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
            warning: false,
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
                    warning: false,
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
                    warning: false,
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
    let general_val = if status.subagent_general_enabled {
        format!("{}  {}", glyphs::ON, rust_i18n::t!("onboarding.on"))
    } else {
        format!("{}  {}", glyphs::OFF, rust_i18n::t!("onboarding.off"))
    };
    vec![render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::GENERAL_SUBAGENT).as_ref(),
            value: &general_val,
            meta: "",
            inherited: false,
            focused: content_focused && flow.content_index == 0,
            muted_value: !status.subagent_general_enabled,
            warning: false,
            prefix: None,
        },
        20,
        width,
        theme,
    )]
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

            let desc = ext
                .description
                .clone()
                .unwrap_or_else(|| rust_i18n::t!(super::strings::EXTENSION_FALLBACK).to_string());
            let meta = ext.source_label.clone();
            let label = ext.name.clone();
            let line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: &desc,
                    meta: &meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: false,
                    warning: false,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            );
            lines.push(line);
        }
    }

    lines
}
