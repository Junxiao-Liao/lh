use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use super::{action::Action, gate::ApprovalGate, verdict::Decision};

/// A tool may ask this view for a decision but cannot install the reviewer or
/// answerer that make it.
///
/// ```compile_fail
/// fn install(approver: &mut lh_core::tools::Approver<'_>) {
///     approver.set_reviewer(Box::new(lh_core::tools::FailClosedReviewer));
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Approver<'a> {
    gate: &'a ApprovalGate,
}

impl<'a> Approver<'a> {
    pub(super) fn new(gate: &'a ApprovalGate) -> Self {
        Self { gate }
    }

    pub async fn authorize(
        &self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Decision {
        self.gate.authorize(action, call_entry, now).await
    }
}
