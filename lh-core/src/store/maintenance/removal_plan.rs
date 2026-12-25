use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use crate::store::TimestampMs;

use super::{
    items::{ProjectInventory, SpoolFile, StoredItem, StoredSession},
    keys::StoragePolicy,
};

const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug)]
pub(super) struct Conversation {
    pub(super) db_path: PathBuf,
    pub(super) parent: Option<StoredSession>,
    pub(super) children: Vec<StoredSession>,
}

impl Conversation {
    pub(super) fn sessions(&self) -> impl Iterator<Item = &StoredSession> {
        self.parent.iter().chain(&self.children)
    }

    pub(super) fn total_bytes(&self) -> u64 {
        self.sessions()
            .map(|session| session.item.total_bytes)
            .fold(0, u64::saturating_add)
    }

    fn last_used_ms(&self) -> i64 {
        self.sessions()
            .map(|session| session.item.last_used_ms)
            .max()
            .unwrap_or_default()
    }

    fn in_use(&self) -> bool {
        self.sessions().any(|session| session.item.in_use)
    }
}

#[derive(Clone, Debug)]
pub(super) struct SpoolTrim {
    pub(super) conversation: Conversation,
    pub(super) files: Vec<SpoolFile>,
}

#[derive(Clone, Debug)]
pub(super) struct RemovalPlan {
    pub(super) conversations: Vec<Conversation>,
    pub(super) runs: Vec<StoredItem>,
    pub(super) spools: Vec<SpoolTrim>,
}

pub(super) fn plan_removal(
    inventory: ProjectInventory,
    policy: StoragePolicy,
    now: TimestampMs,
) -> RemovalPlan {
    let max_age_ms = i64::from(policy.max_session_age_days).saturating_mul(MS_PER_DAY);
    let is_expired = |last_used_ms: i64| now.0.saturating_sub(last_used_ms) > max_age_ms;
    let (complete, orphaned): (Vec<_>, Vec<_>) = group_conversations(inventory.sessions)
        .into_iter()
        .filter(|conversation| !conversation.in_use())
        .partition(|conversation| conversation.parent.is_some());
    let (kept, expired) = split_by_limit(
        complete,
        policy.max_sessions_per_project,
        Conversation::last_used_ms,
        is_expired,
    );
    let (kept_runs, expired_runs) = split_by_limit(
        inventory
            .runs
            .into_iter()
            .filter(|run| !run.in_use)
            .collect(),
        policy.max_deep_research_runs_per_project,
        |run| run.last_used_ms,
        is_expired,
    );
    let conversations: Vec<Conversation> = orphaned.into_iter().chain(expired).collect();
    let planned_bytes = conversations
        .iter()
        .map(Conversation::total_bytes)
        .chain(expired_runs.iter().map(|run| run.total_bytes))
        .fold(0, u64::saturating_add);
    let excess_bytes = inventory
        .total_bytes
        .saturating_sub(planned_bytes)
        .saturating_sub(policy.max_project_bytes);
    let over_budget = plan_over_budget(kept, kept_runs, excess_bytes);
    RemovalPlan {
        conversations: conversations
            .into_iter()
            .chain(over_budget.conversations)
            .collect(),
        runs: expired_runs.into_iter().chain(over_budget.runs).collect(),
        spools: over_budget.spools,
    }
}

fn group_conversations(sessions: Vec<StoredSession>) -> Vec<Conversation> {
    let parents: HashMap<String, String> = sessions
        .iter()
        .filter_map(|session| Some((session.item.id.clone(), session.parent_id.clone()?)))
        .collect();
    let mut conversations: BTreeMap<String, Conversation> = BTreeMap::new();
    for session in sessions {
        let id = top_session_id(&session.item.id, &parents);
        let is_top = id == session.item.id;
        let conversation = conversations
            .entry(id.clone())
            .or_insert_with(|| Conversation {
                db_path: session.item.db_path.with_file_name(format!("{id}.db")),
                parent: None,
                children: Vec::new(),
            });
        if is_top {
            conversation.parent = Some(session);
        } else {
            conversation.children.push(session);
        }
    }
    conversations.into_values().collect()
}

fn top_session_id(id: &str, parents: &HashMap<String, String>) -> String {
    std::iter::successors(Some(id), |current| {
        parents.get(*current).map(String::as_str)
    })
    .take(parents.len() + 2)
    .enumerate()
    .last()
    .filter(|(steps, _)| *steps <= parents.len())
    .map_or_else(|| id.to_owned(), |(_, top)| top.to_owned())
}

fn split_by_limit<T>(
    mut items: Vec<T>,
    limit: u32,
    last_used_ms: impl Fn(&T) -> i64,
    is_expired: impl Fn(i64) -> bool,
) -> (Vec<T>, Vec<T>) {
    items.sort_by_key(|item| Reverse(last_used_ms(item)));
    let kept = items
        .iter()
        .take(limit as usize)
        .take_while(|item| !is_expired(last_used_ms(item)))
        .count();
    let removed = items.split_off(kept);
    (items, removed)
}

fn plan_over_budget(
    mut kept_newest_first: Vec<Conversation>,
    kept_runs_newest_first: Vec<StoredItem>,
    excess_bytes: u64,
) -> RemovalPlan {
    let mut spools: Vec<(usize, SpoolFile)> = kept_newest_first
        .iter()
        .enumerate()
        .flat_map(|(position, conversation)| {
            conversation
                .sessions()
                .flat_map(|session| session.spools.iter().cloned())
                .map(move |file| (position, file))
        })
        .collect();
    spools.sort_by_key(|(_, file)| file.modified);
    let (spools, excess_bytes) = take_until_freed(spools, excess_bytes, |(_, file)| file.bytes);
    let (runs, excess_bytes) = take_until_freed(
        kept_runs_newest_first.into_iter().rev(),
        excess_bytes,
        |run| run.total_bytes,
    );
    let mut trimmed: BTreeMap<usize, Vec<SpoolFile>> = BTreeMap::new();
    for (position, file) in spools {
        trimmed.entry(position).or_default().push(file);
    }
    let (oldest, _) = take_until_freed(
        kept_newest_first.iter().enumerate().rev(),
        excess_bytes,
        |(position, conversation)| {
            let already_freed = trimmed
                .get(position)
                .into_iter()
                .flatten()
                .map(|file| file.bytes)
                .fold(0, u64::saturating_add);
            conversation.total_bytes().saturating_sub(already_freed)
        },
    );
    let still_kept = kept_newest_first.len().saturating_sub(oldest.len());
    let conversations = kept_newest_first.split_off(still_kept);
    RemovalPlan {
        conversations,
        runs,
        spools: kept_newest_first
            .into_iter()
            .enumerate()
            .filter_map(|(position, conversation)| {
                Some(SpoolTrim {
                    files: trimmed.remove(&position)?,
                    conversation,
                })
            })
            .collect(),
    }
}

fn take_until_freed<T>(
    items: impl IntoIterator<Item = T>,
    excess_bytes: u64,
    bytes: impl Fn(&T) -> u64,
) -> (Vec<T>, u64) {
    let mut remaining = excess_bytes;
    let taken = items
        .into_iter()
        .map_while(|item| {
            (remaining > 0).then(|| {
                remaining = remaining.saturating_sub(bytes(&item));
                item
            })
        })
        .collect();
    (taken, remaining)
}
