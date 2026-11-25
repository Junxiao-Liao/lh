use std::collections::BTreeSet;

use rust_i18n::t;

use super::strings::{MASKED_OUTPUT, MASKED_OUTPUT_FILE};
use crate::{
    entry_tree::{EntryKind, MessageEntry},
    tools::results::{payload_tool_result, render_tool_result},
};

pub const KEEP_BOUNDARIES: usize = 2;
pub const MASK_MIN_CHARS: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaskPlan {
    pub call_ids: BTreeSet<String>,
}

impl MaskPlan {
    pub fn contains(&self, call_id: &str) -> bool {
        self.call_ids.contains(call_id)
    }
}

pub fn plan_mask(entries: &[MessageEntry]) -> MaskPlan {
    let cutoff = entries
        .iter()
        .rev()
        .filter(|entry| entry.kind == EntryKind::TurnBoundary)
        .nth(KEEP_BOUNDARIES - 1)
        .map(|entry| entry.ordinal);
    let Some(cutoff) = cutoff else {
        return MaskPlan::default();
    };
    let mut call_ids = BTreeSet::new();
    for entry in entries {
        if entry.ordinal >= cutoff || entry.kind != EntryKind::ToolResult {
            continue;
        }
        let Ok(result) = payload_tool_result(&entry.payload) else {
            continue;
        };
        if render_tool_result(&result).chars().count() > MASK_MIN_CHARS {
            call_ids.insert(result.call_id);
        }
    }
    MaskPlan { call_ids }
}

pub fn masked_text(result: &crate::tools::results::ToolResult) -> String {
    let rendered = render_tool_result(result);
    let header = rendered.lines().next().unwrap_or_default();
    let note = match &result.output_file {
        Some(file) => t!(MASKED_OUTPUT_FILE, path = file.path.as_str()).to_string(),
        None => t!(MASKED_OUTPUT).to_string(),
    };
    format!("{header}\n\n{note}")
}