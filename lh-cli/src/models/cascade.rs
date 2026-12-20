use lh_core::WriteScope;

use super::effort::clamp_effort;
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

    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Reviewer => "Reviewer",
            Self::EditApply => "Edit apply",
            Self::SubagentsDefault => "Subagents",
            Self::SubagentsExplore => "Explore",
            Self::SubagentsGeneral => "General",
            Self::DynamicWorkflows => "Dynamic Workflows",
            Self::DeepResearch => "Deep Research",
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

    pub fn description(self) -> &'static str {
        match self {
            Self::Primary => {
                "This is your primary model. Reviewer, edit apply, subagents, dynamic workflows, and deep research inherit it unless you override them."
            }
            Self::Reviewer => {
                "Reviewer judges risky tool calls in auto modes. It follows Primary unless you pin its own model and effort."
            }
            Self::EditApply => {
                "Fast apply model used when edit.mode is set to lazy. Follows Primary unless overridden."
            }
            Self::SubagentsDefault => {
                "Default model and effort for delegated subagents. Explore, General, and Dynamic Workflows inherit it unless overridden."
            }
            Self::SubagentsExplore => {
                "Read-only codebase exploration subagent. Follows Subagents unless overridden."
            }
            Self::SubagentsGeneral => {
                "Write-capable general subagent. Follows Subagents unless overridden."
            }
            Self::DynamicWorkflows => {
                "Default model and effort for child agents spawned by dynamic Lua workflows."
            }
            Self::DeepResearch => {
                "Dedicated model and effort for /deep-research runs. Follows Primary unless overridden."
            }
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
