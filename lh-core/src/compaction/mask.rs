use std::{collections::BTreeMap, ops::Range};

use crate::prompts::{prompt_text, render_template};
use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    tools::results::{ToolResult, payload_tool_result, render_tool_result},
};

const MASKED_OUTPUT: &str = include_str!("../../prompts/compaction/masked_output.md");
const MASKED_OUTPUT_FILE: &str = include_str!("../../prompts/compaction/masked_output_file.md");

const KEEP_BOUNDARIES: usize = 2;
pub(crate) const MASK_MIN_CHARS: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaskPlan {
    headers: BTreeMap<String, String>,
    changed_at: Option<EntryOrdinal>,
}

impl MaskPlan {
    pub fn contains(&self, call_id: &str) -> bool {
        self.headers.contains_key(call_id)
    }

    pub(crate) fn changed_at(&self) -> Option<EntryOrdinal> {
        self.changed_at
    }

    pub(crate) fn masked_text(&self, result: &ToolResult) -> Option<String> {
        self.headers
            .get(&result.call_id)
            .map(|header| format_masked(header, result))
    }
}

struct MaskStep {
    masked_entries: usize,
    changed_at: EntryOrdinal,
}

pub(crate) fn plan_mask(entries: &[&MessageEntry]) -> MaskPlan {
    let Some(step) = last_worthwhile_step(entries) else {
        return MaskPlan::default();
    };
    let headers = entries
        .iter()
        .take(step.masked_entries)
        .filter(|entry| may_be_masked(entry))
        .filter_map(|entry| payload_tool_result(&entry.payload).ok())
        .filter_map(|result| {
            let rendered = render_tool_result(&result);
            let header = rendered.lines().next().unwrap_or_default().to_owned();
            (rendered.chars().count() > MASK_MIN_CHARS).then_some((result.call_id, header))
        })
        .collect();
    MaskPlan {
        headers,
        changed_at: Some(step.changed_at),
    }
}

fn last_worthwhile_step(entries: &[&MessageEntry]) -> Option<MaskStep> {
    let boundaries: Vec<(usize, EntryOrdinal)> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.kind == EntryKind::TurnBoundary)
        .map(|(index, entry)| (index, entry.ordinal))
        .collect();
    let older = boundaries.iter();
    let latest = boundaries.iter().skip(KEEP_BOUNDARIES - 1);
    older
        .zip(latest)
        .fold(None, |step, (&(old_end, _), &(now, ordinal))| {
            let masked_before = step
                .as_ref()
                .map_or(0, |step: &MaskStep| step.masked_entries);
            if removes_more_than_it_repeats(entries, masked_before..old_end, now) {
                Some(MaskStep {
                    masked_entries: old_end,
                    changed_at: ordinal,
                })
            } else {
                step
            }
        })
}

fn removes_more_than_it_repeats(
    entries: &[&MessageEntry],
    newly_old: Range<usize>,
    now: usize,
) -> bool {
    let start = newly_old.start;
    let candidates = entries.get(newly_old).unwrap_or_default();
    let Some(first) = candidates.iter().position(|entry| may_be_masked(entry)) else {
        return false;
    };
    let removed = payload_bytes(candidates.iter().filter(|entry| may_be_masked(entry)));
    let after_first = payload_bytes(entries.iter().take(now).skip(start + first));
    removed >= after_first - removed
}

fn may_be_masked(entry: &MessageEntry) -> bool {
    entry.kind == EntryKind::ToolResult && entry.payload.len() > MASK_MIN_CHARS
}

fn payload_bytes<'a>(entries: impl Iterator<Item = &'a &'a MessageEntry>) -> usize {
    entries.map(|entry| entry.payload.len()).sum()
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
