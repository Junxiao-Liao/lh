use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use crate::tools::approval::{action::Action, gate::ApprovalGate, verdict::Decision};

#[derive(Clone, Copy)]
pub struct Approver<'a> {
    gate: &'a ApprovalGate,
}

impl<'a> Approver<'a> {
    pub(in crate::tools::approval) fn new(gate: &'a ApprovalGate) -> Self {
        Self { gate }
    }

    pub async fn authorize(
        &self,
        action: &Action,
        call_entry: EntryOrdinal,
        now: TimestampMs,
        cancel: &CancellationToken,
    ) -> Decision {
        self.gate.authorize(action, call_entry, now, cancel).await
    }

    pub(crate) fn add_user_wait(&self, call_entry: EntryOrdinal, waited: Duration) {
        self.gate.add_user_wait(call_entry, waited);
    }
}
