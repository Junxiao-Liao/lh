use std::num::NonZeroU16;

use super::{
    Session, SessionMetadata,
    error::SessionError,
    turn_loop::TurnLoopError,
    usage_store::RequestUsages,
    usage_totals::{UsageTotals, usage_totals},
};
use crate::{
    entry_tree::{EntryOrdinal, EntryTree, MessageEntry},
    store::SessionDatabase,
};

pub struct ReadOnlySession {
    database: SessionDatabase,
}

impl ReadOnlySession {
    pub(crate) fn new(database: SessionDatabase) -> Self {
        Self { database }
    }

    pub async fn metadata(&self) -> Result<SessionMetadata, SessionError> {
        Session::new(&self.database).metadata().await
    }

    pub async fn history_page(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, TurnLoopError> {
        EntryTree::new(&self.database)
            .entries_after(after, limit)
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub async fn active_branch_entries(&self) -> Result<Vec<MessageEntry>, TurnLoopError> {
        let tree = EntryTree::new(&self.database);
        let Some(leaf) = tree.active_leaf().await.map_err(TurnLoopError::EntryTree)? else {
            return Ok(Vec::new());
        };
        tree.branch_entries(leaf, None)
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub async fn usage_totals(&self) -> Result<UsageTotals, TurnLoopError> {
        let rows = RequestUsages::new(&self.database).all().await?;
        Ok(usage_totals(&rows))
    }
}
