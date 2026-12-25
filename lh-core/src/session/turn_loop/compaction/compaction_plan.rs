use crate::{
    compaction::{estimate_entries, select_cut, should_compact, tail_budget},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    provider::Usage,
    request_construction::UsageBaseline,
};

pub(in crate::session::turn_loop) struct PlannedCut {
    pub keep_index: usize,
    pub summarize_through: EntryOrdinal,
    pub previous_summary: Option<i64>,
}

pub(in crate::session::turn_loop) fn usage_baseline(
    entries: &[MessageEntry],
    last_turn: Option<(Usage, EntryOrdinal)>,
) -> Option<UsageBaseline> {
    let (reported, leaf) = last_turn?;
    let last_summary = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal);
    if !last_summary.is_none_or(|summary| leaf >= summary) {
        return None;
    }
    let position = entries.iter().position(|entry| entry.ordinal == leaf)?;
    let trailing_estimate = estimate_entries(
        entries
            .get(position + 1..)
            .unwrap_or_default()
            .iter()
            .filter(|entry| !is_part_of_the_reported_answer(entry.kind)),
    );
    Some(UsageBaseline {
        reported,
        trailing_estimate,
    })
}

fn is_part_of_the_reported_answer(kind: EntryKind) -> bool {
    matches!(
        kind,
        EntryKind::AssistantReasoning
            | EntryKind::PartialAssistant
            | EntryKind::AssistantMessage
            | EntryKind::ToolCall
    )
}

pub(in crate::session::turn_loop) fn plan_cut(
    entries: &[MessageEntry],
    tokens: u64,
    window: Option<u64>,
    output_limit: Option<u64>,
    is_auto: bool,
) -> Option<PlannedCut> {
    if is_auto && !should_compact(tokens, window, output_limit) {
        return None;
    }
    let budget = if is_auto {
        tail_budget(window.unwrap_or(tokens))
    } else {
        tail_budget(window.unwrap_or(tokens)).min(estimate_entries(entries) / 2)
    };
    let cut = select_cut(entries, budget)?;
    let keep_index = entries
        .iter()
        .position(|entry| entry.ordinal == cut.keep_from)?;
    let previous_summary = entries
        .get(..keep_index)
        .unwrap_or_default()
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal.0);
    Some(PlannedCut {
        keep_index,
        summarize_through: cut.summarize_through,
        previous_summary,
    })
}
