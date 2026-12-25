use super::removal_plan::{Conversation, RemovalPlan};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub projects_scanned: usize,
    pub sessions_removed: usize,
    pub child_sessions_removed: usize,
    pub spool_files_removed: usize,
    pub deep_research_runs_removed: usize,
    pub deep_research_runs_kept: usize,
    pub staging_bytes_removed: u64,
    pub cache_bytes_removed: u64,
    pub bytes_reclaimed: u64,
    pub sandbox_cache_kept: bool,
    pub dry_run: bool,
}

impl PruneReport {
    pub(super) fn planned(plan: &RemovalPlan) -> Self {
        let conversations = plan.conversations.iter().map(Self::planned_conversation);
        let spools = plan
            .spools
            .iter()
            .flat_map(|trim| &trim.files)
            .map(|file| Self::for_spool(file.bytes));
        conversations
            .chain(spools)
            .fold(Self::default(), Self::merged)
    }

    fn planned_conversation(conversation: &Conversation) -> Self {
        let parent = conversation
            .parent
            .iter()
            .map(|session| Self::for_session(session.item.total_bytes));
        let children = conversation
            .children
            .iter()
            .map(|session| Self::for_child_session(session.item.total_bytes));
        parent.chain(children).fold(Self::default(), Self::merged)
    }

    pub(super) fn for_session(bytes: u64) -> Self {
        Self {
            sessions_removed: 1,
            bytes_reclaimed: bytes,
            ..Self::default()
        }
    }

    pub(super) fn for_child_session(bytes: u64) -> Self {
        Self {
            child_sessions_removed: 1,
            bytes_reclaimed: bytes,
            ..Self::default()
        }
    }

    pub(super) fn for_research_run(bytes: u64) -> Self {
        Self {
            deep_research_runs_removed: 1,
            bytes_reclaimed: bytes,
            ..Self::default()
        }
    }

    pub(super) fn for_kept_research_run() -> Self {
        Self {
            deep_research_runs_kept: 1,
            ..Self::default()
        }
    }

    pub(super) fn for_spool(bytes: u64) -> Self {
        Self {
            spool_files_removed: 1,
            bytes_reclaimed: bytes,
            ..Self::default()
        }
    }

    pub(super) fn removed_items(&self) -> usize {
        self.sessions_removed
            + self.child_sessions_removed
            + self.deep_research_runs_removed
            + self.spool_files_removed
    }

    pub(super) fn merged(self, other: Self) -> Self {
        Self {
            projects_scanned: self.projects_scanned + other.projects_scanned,
            sessions_removed: self.sessions_removed + other.sessions_removed,
            child_sessions_removed: self.child_sessions_removed + other.child_sessions_removed,
            spool_files_removed: self.spool_files_removed + other.spool_files_removed,
            deep_research_runs_removed: self.deep_research_runs_removed
                + other.deep_research_runs_removed,
            deep_research_runs_kept: self.deep_research_runs_kept + other.deep_research_runs_kept,
            staging_bytes_removed: self
                .staging_bytes_removed
                .saturating_add(other.staging_bytes_removed),
            cache_bytes_removed: self
                .cache_bytes_removed
                .saturating_add(other.cache_bytes_removed),
            bytes_reclaimed: self.bytes_reclaimed.saturating_add(other.bytes_reclaimed),
            sandbox_cache_kept: self.sandbox_cache_kept || other.sandbox_cache_kept,
            dry_run: self.dry_run || other.dry_run,
        }
    }
}
