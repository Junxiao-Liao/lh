use crate::store::{EntryOrdinal, TimestampMs};

use super::{action::Action, gate::ApprovalGate, verdict::Decision};

/// A tool may ask this view for a decision but cannot install the reviewer or
/// answerer that make it.
///
/// ```compile_fail
/// fn install(approver: &mut lh_core::tools::Approver<'_>) {
///     approver.set_reviewer(Box::new(lh_core::tools::FailClosedReviewer));
/// }
/// ```
pub struct Approver<'a> {
    gate: &'a mut ApprovalGate,
}

impl<'a> Approver<'a> {
    pub(super) fn new(gate: &'a mut ApprovalGate) -> Self {
        Self { gate }
    }

    pub async fn authorize(
        &mut self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Decision {
        self.gate.authorize(action, call_entry, now).await
    }
}
