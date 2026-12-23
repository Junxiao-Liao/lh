use lh_core::api::config::WriteScope;
use rust_i18n::t;

use super::{
    effort::clamp_effort,
    strings::{
        SLOT_DEEP_RESEARCH, SLOT_DEEP_RESEARCH_DESCRIPTION, SLOT_DYNAMIC_WORKFLOWS,
        SLOT_DYNAMIC_WORKFLOWS_DESCRIPTION, SLOT_EDIT_APPLY, SLOT_EDIT_APPLY_DESCRIPTION,
        SLOT_EXPLORE, SLOT_EXPLORE_DESCRIPTION, SLOT_GENERAL, SLOT_GENERAL_DESCRIPTION,
        SLOT_PRIMARY, SLOT_PRIMARY_DESCRIPTION, SLOT_REVIEWER, SLOT_REVIEWER_DESCRIPTION,
        SLOT_SUBAGENTS, SLOT_SUBAGENTS_DESCRIPTION,
    },
};
use crate::config::KeyRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSlot {
    Primary,
    Reviewer,
    EditApply,
    SubagentsDefault,
    SubagentsExplore,
    SubagentsGeneral,
    DynamicWorkflows,
    DeepResearch,
}

impl ModelSlot {
    pub const ALL: &'static [ModelSlot] = &[
        Self::Primary,
        Self::Reviewer,
        Self::EditApply,
        Self::SubagentsDefault,
        Self::SubagentsExplore,
        Self::SubagentsGeneral,
        Self::DynamicWorkflows,
        Self::DeepResearch,
    ];

    pub fn model_key(self) -> &'static str {
        match self {
            Self::Primary => "model",
            Self::Reviewer => "approval.reviewer.model",
            Self::EditApply => "edit.apply_model",
            Self::SubagentsDefault => "subagents.default_model",
            Self::SubagentsExplore => "subagents.models.explore",
            Self::SubagentsGeneral => "subagents.models.general",
            Self::DynamicWorkflows => "dynamic_workflows.default_model",
            Self::DeepResearch => "deep_research.model",
        }
    }

    pub fn effort_key(self) -> &'static str {
        match self {
            Self::Primary => "thinking",
            Self::Reviewer => "approval.reviewer.effort",
            Self::EditApply => "edit.apply_effort",
            Self::SubagentsDefault => "subagents.default_effort",
            Self::SubagentsExplore => "subagents.efforts.explore",
            Self::SubagentsGeneral => "subagents.efforts.general",
            Self::DynamicWorkflows => "dynamic_workflows.default_effort",
            Self::DeepResearch => "deep_research.effort",
        }
    }

    pub fn parent(self) -> Option<ModelSlot> {
        match self {
            Self::Primary => None,
            Self::Reviewer | Self::EditApply | Self::SubagentsDefault | Self::DeepResearch => {
                Some(Self::Primary)
            }
            Self::SubagentsExplore | Self::SubagentsGeneral | Self::DynamicWorkflows => {
                Some(Self::SubagentsDefault)
            }
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Primary => t!(SLOT_PRIMARY).to_string(),
            Self::Reviewer => t!(SLOT_REVIEWER).to_string(),
            Self::EditApply => t!(SLOT_EDIT_APPLY).to_string(),
            Self::SubagentsDefault => t!(SLOT_SUBAGENTS).to_string(),
            Self::SubagentsExplore => t!(SLOT_EXPLORE).to_string(),
            Self::SubagentsGeneral => t!(SLOT_GENERAL).to_string(),
            Self::DynamicWorkflows => t!(SLOT_DYNAMIC_WORKFLOWS).to_string(),
            Self::DeepResearch => t!(SLOT_DEEP_RESEARCH).to_string(),
        }
    }

    pub fn tree_prefix(self, visible: &[ModelSlot]) -> String {
        let Some(parent) = self.parent() else {
            return String::new();
        };
        let connector = if is_last_visible_sibling(self, parent, visible) {
            "└─ "
        } else {
            "├─ "
        };
        if parent == Self::Primary {
            return connector.to_owned();
        }
        let ancestor = if is_last_visible_sibling(parent, Self::Primary, visible) {
            "   "
        } else {
            "│  "
        };
        format!("{ancestor}{connector}")
    }

    pub fn description(self) -> String {
        match self {
            Self::Primary => t!(SLOT_PRIMARY_DESCRIPTION).to_string(),
            Self::Reviewer => t!(SLOT_REVIEWER_DESCRIPTION).to_string(),
            Self::EditApply => t!(SLOT_EDIT_APPLY_DESCRIPTION).to_string(),
            Self::SubagentsDefault => t!(SLOT_SUBAGENTS_DESCRIPTION).to_string(),
            Self::SubagentsExplore => t!(SLOT_EXPLORE_DESCRIPTION).to_string(),
            Self::SubagentsGeneral => t!(SLOT_GENERAL_DESCRIPTION).to_string(),
            Self::DynamicWorkflows => t!(SLOT_DYNAMIC_WORKFLOWS_DESCRIPTION).to_string(),
            Self::DeepResearch => t!(SLOT_DEEP_RESEARCH_DESCRIPTION).to_string(),
        }
    }

    pub fn from_model_key(key: &str) -> Option<ModelSlot> {
        Self::ALL
            .iter()
            .copied()
            .find(|slot| slot.model_key() == key)
    }
}

fn is_last_visible_sibling(slot: ModelSlot, parent: ModelSlot, visible: &[ModelSlot]) -> bool {
    visible
        .iter()
        .copied()
        .rfind(|candidate| candidate.parent() == Some(parent))
        == Some(slot)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSlot {
    pub model: Option<String>,
    pub effort: f64,
    pub inherited: bool,
    pub source: Option<WriteScope>,
}

pub fn resolve_slot(slot: ModelSlot, rows: &[KeyRow]) -> ResolvedSlot {
    let model_row = rows.iter().find(|row| row.name == slot.model_key());
    let effort_row = rows.iter().find(|row| row.name == slot.effort_key());
    let explicit_effort = effort_row
        .filter(|row| !row.value.trim().is_empty() && row.source.is_some())
        .and_then(|row| row.value.trim().parse::<f64>().ok())
        .map(clamp_effort);

    if slot == ModelSlot::Primary {
        let model = model_row
            .map(|row| row.value.trim())
            .filter(|val| !val.is_empty())
            .map(str::to_owned);
        let fallback_effort = effort_row
            .and_then(|row| row.value.trim().parse::<f64>().ok())
            .map(clamp_effort)
            .unwrap_or(0.0);
        return ResolvedSlot {
            model,
            effort: explicit_effort.unwrap_or(fallback_effort),
            inherited: false,
            source: model_row.and_then(|row| row.source),
        };
    }

    if let Some(row) = model_row
        && row.source.is_some()
        && !row.value.trim().is_empty()
    {
        let parent_effort = slot
            .parent()
            .map(|parent| resolve_slot(parent, rows).effort)
            .unwrap_or(0.0);
        return ResolvedSlot {
            model: Some(row.value.trim().to_owned()),
            effort: explicit_effort.unwrap_or(parent_effort),
            inherited: false,
            source: row.source,
        };
    }

    match slot.parent() {
        Some(parent) => {
            let mut resolved = resolve_slot(parent, rows);
            resolved.inherited = true;
            resolved.source = None;
            resolved
        }
        None => ResolvedSlot {
            model: None,
            effort: 0.0,
            inherited: true,
            source: None,
        },
    }
}

pub fn short_model_name(reference: &str) -> String {
    let trimmed = reference.trim();
    match trimmed.split_once('/') {
        Some((_, rest)) if !rest.is_empty() => rest.to_owned(),
        _ => trimmed.to_owned(),
    }
}
