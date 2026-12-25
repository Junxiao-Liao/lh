use super::steps::OnboardingStep;
use crate::{config::ExtensionSummary, ui::wrap_line};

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
    pub extensions: &'a [ExtensionSummary],
}

#[cfg(feature = "bundled")]
pub fn permission_modes() -> &'static [(&'static str, &'static str)] {
    &[
        ("manual", "onboarding.permission_manual_summary"),
        ("allow_edits", "onboarding.permission_allow_edits_summary"),
        ("auto", "onboarding.permission_auto_summary"),
        ("more_auto", "onboarding.permission_more_auto_summary"),
        ("yolo", "onboarding.permission_yolo_summary"),
    ]
}

#[cfg(not(feature = "bundled"))]
pub fn permission_modes() -> &'static [(&'static str, &'static str)] {
    &[
        ("manual", "onboarding.permission_manual_summary"),
        ("allow_edits", "onboarding.permission_allow_edits_summary"),
        ("auto", "onboarding.permission_auto_summary"),
        ("yolo", "onboarding.permission_yolo_summary"),
    ]
}

pub fn edit_modes() -> &'static [(&'static str, &'static str)] {
    &[
        ("exact", "onboarding.edit_exact_summary"),
        ("hashline", "onboarding.edit_hashline_summary"),
        ("search_replace", "onboarding.edit_search_replace_summary"),
        ("patch", "onboarding.edit_patch_summary"),
        ("lazy", "onboarding.edit_lazy_summary"),
    ]
}

pub(crate) fn onboarding_description_lines(step: OnboardingStep, width: usize) -> Vec<String> {
    step.description()
        .map_or_default(|text| wrap_line(&text, width.saturating_sub(2).max(8)))
}

pub fn ordered_extension_groups(
    extensions: &[ExtensionSummary],
) -> Vec<(&'static str, Vec<&ExtensionSummary>)> {
    let providers: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_some())
        .collect();
    let tools: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && !ext.tools.is_empty())
        .collect();
    let other: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.tools.is_empty())
        .collect();
    let mut ordered = Vec::new();
    if !providers.is_empty() {
        ordered.push((super::strings::EXTENSIONS_PROVIDERS, providers));
    }
    if !tools.is_empty() {
        ordered.push((super::strings::EXTENSIONS_TOOLS, tools));
    }
    if !other.is_empty() {
        ordered.push((super::strings::EXTENSIONS_OTHER, other));
    }
    ordered
}

pub fn flat_ordered_extensions(extensions: &[ExtensionSummary]) -> Vec<&ExtensionSummary> {
    ordered_extension_groups(extensions)
        .into_iter()
        .flat_map(|(_, group)| group)
        .collect()
}

pub(crate) fn row_lines_for_step(
    step: OnboardingStep,
    provider_count: usize,
    extensions: &[ExtensionSummary],
) -> Vec<(usize, usize)> {
    match step {
        OnboardingStep::Provider => (0..=provider_count).map(|index| (index, index)).collect(),
        OnboardingStep::Permissions => (0..permission_modes().len())
            .map(|index| (index, index))
            .collect(),
        OnboardingStep::Editing => (0..edit_modes().len())
            .map(|index| (index, index))
            .collect(),
        OnboardingStep::Subagents => vec![(0, 0)],
        OnboardingStep::Extensions => {
            let mut rows = Vec::new();
            let mut line_index = 0usize;
            let mut row_index = 0usize;
            for (section_index, (_, group)) in
                ordered_extension_groups(extensions).iter().enumerate()
            {
                if section_index > 0 {
                    line_index += 1;
                }
                line_index += 1;
                for _ in group {
                    rows.push((line_index, row_index));
                    line_index += 1;
                    row_index += 1;
                }
            }
            rows
        }
        OnboardingStep::Model => Vec::new(),
    }
}
