use crate::{
    compaction::{estimate_entries, room_for_input, step_starts, tail_budget, tail_start},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    provider::Usage,
    request_construction::UsageBaseline,
};

pub(in crate::session::turn_loop) enum Trigger {
    TurnEnd,
    WithinTurn,
    Overflow,
    Manual(Option<String>),
}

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
        EntryKind::AssistantReasoning | EntryKind::AssistantMessage | EntryKind::ToolCall
    )
}

pub(in crate::session::turn_loop) fn plan_cut(
    entries: &[MessageEntry],
    leaf: EntryOrdinal,
    tokens: u64,
    (window, output_limit): (Option<u64>, Option<u64>),
    trigger: &Trigger,
) -> Option<PlannedCut> {
    let room = window.map(|window| room_for_input(window, output_limit));
    let excess = room.map_or(0, |room| tokens.saturating_sub(room));
    if excess == 0 && matches!(trigger, Trigger::TurnEnd | Trigger::WithinTurn) {
        return None;
    }
    let tail = tail_budget(window.unwrap_or(tokens));
    let budget = match trigger {
        Trigger::TurnEnd | Trigger::WithinTurn => tail,
        Trigger::Overflow | Trigger::Manual(_) => tail.min(estimate_entries(entries) / 2),
    };
    let starts = step_starts(entries);
    let tail_start = tail_start(entries, budget);
    let within_budget = starts.iter().copied().find(|start| *start >= tail_start);
    let keep_index = match trigger {
        Trigger::TurnEnd | Trigger::Manual(_) => within_budget?,
        Trigger::WithinTurn => within_budget
            .or(starts.last().copied())
            .filter(|start| estimate_entries(entries.iter().take(*start)) > excess)?,
        Trigger::Overflow => within_budget.unwrap_or(entries.len()),
    };
    let summarize_through = match entries.get(keep_index) {
        Some(first_kept) => first_kept.parent?,
        None => leaf,
    };
    let previous_summary = entries
        .iter()
        .take(keep_index)
        .filter(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal.0)
        .next_back();
    Some(PlannedCut {
        keep_index,
        summarize_through,
        previous_summary,
    })
}
