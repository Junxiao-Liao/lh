use crate::entry_tree::{EntryKind, EntryOrdinal, MessageEntry};

use super::{
    mask::{MaskPlan, plan_mask},
    summary::{CompactionSummaryPayload, decode_summary},
};

impl CompactionSummaryPayload {
    pub(crate) fn keeps(&self, earlier: &MessageEntry) -> bool {
        earlier.ordinal > EntryOrdinal(self.covered_end)
            && earlier.kind != EntryKind::CompactionSummary
    }
}

pub fn plan_branch_mask(branch: &[MessageEntry]) -> MaskPlan {
    plan_mask(&entries_in_context(branch))
}

fn entries_in_context(branch: &[MessageEntry]) -> Vec<&MessageEntry> {
    let summary_index = branch
        .iter()
        .rposition(|entry| entry.kind == EntryKind::CompactionSummary);
    let Some((earlier, [summary, later @ ..])) =
        summary_index.and_then(|index| branch.split_at_checked(index))
    else {
        return branch.iter().collect();
    };
    let payload = decode_summary(&summary.payload).ok();
    let kept = earlier
        .iter()
        .filter(|entry| payload.as_ref().is_some_and(|payload| payload.keeps(entry)));
    std::iter::once(summary).chain(kept).chain(later).collect()
}
