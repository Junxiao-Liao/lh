use std::collections::{BTreeMap, BTreeSet};

use crate::prompts::{prompt_text, render_template};
use crate::{
    entry_tree::{EntryKind, MessageEntry},
    tools::results::{ToolResult, payload_tool_result, render_tool_result},
};

const MASKED_OUTPUT: &str = include_str!("../../prompts/compaction/masked_output.md");
const MASKED_OUTPUT_FILE: &str = include_str!("../../prompts/compaction/masked_output_file.md");

pub(super) const KEEP_BOUNDARIES: usize = 2;
pub(super) const MASK_MIN_CHARS: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaskPlan {
    pub call_ids: BTreeSet<String>,
    headers: BTreeMap<String, String>,
}

impl MaskPlan {
    pub fn contains(&self, call_id: &str) -> bool {
        self.call_ids.contains(call_id)
    }

    pub fn masked_text(&self, result: &ToolResult) -> String {
        match self.headers.get(&result.call_id) {
            Some(header) => format_masked(header, result),
            None => masked_text(result),
        }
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
    let mut headers = BTreeMap::new();
    for entry in entries {
        if entry.ordinal >= cutoff || entry.kind != EntryKind::ToolResult {
            continue;
        }
        let Ok(result) = payload_tool_result(&entry.payload) else {
            continue;
        };
        let rendered = render_tool_result(&result);
        if rendered.chars().count() > MASK_MIN_CHARS {
            let header = rendered.lines().next().unwrap_or_default().to_owned();
            headers.insert(result.call_id.clone(), header);
            call_ids.insert(result.call_id);
        }
    }
    MaskPlan { call_ids, headers }
}

pub(super) fn masked_text(result: &ToolResult) -> String {
    let rendered = render_tool_result(result);
    let header = rendered.lines().next().unwrap_or_default();
    format_masked(header, result)
}

fn format_masked(header: &str, result: &ToolResult) -> String {
    let note = match &result.output_file {
        Some(file) => render_template(
            prompt_text(MASKED_OUTPUT_FILE),
            &[("path", file.path.as_str())],
        ),
        None => prompt_text(MASKED_OUTPUT).to_owned(),
    };
    format!("{header}\n\n{note}")
}
