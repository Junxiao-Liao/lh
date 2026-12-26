use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use crate::store::TimestampMs;

use super::{
    items::{ProjectInventory, SpoolFile, StoredSession},
    keys::{MAX_UNUSED_OUTPUT_BYTES, StoragePolicy},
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
    pub(super) spools: Vec<SpoolTrim>,
}

pub(super) fn plan_removal(
    inventory: ProjectInventory,
    policy: StoragePolicy,
    now: TimestampMs,
) -> RemovalPlan {
    let is_expired = |last_used_ms: i64| {
        policy.max_session_age_days.is_some_and(|days| {
            now.0.saturating_sub(last_used_ms) > i64::from(days).saturating_mul(MS_PER_DAY)
        })
    };
    let all_output = output_bytes(&inventory.sessions);
    let (complete, orphaned): (Vec<_>, Vec<_>) = group_conversations(inventory.sessions)
        .into_iter()
        .filter(|conversation| !conversation.in_use())
        .partition(|conversation| conversation.parent.is_some());
    let (kept, expired) = split_by_limit(complete, policy.max_sessions_per_project, is_expired);
    let conversations: Vec<Conversation> = orphaned.into_iter().chain(expired).collect();
    let planned_bytes = conversations
        .iter()
        .map(Conversation::total_bytes)
        .fold(0, u64::saturating_add);
    let over_budget = match policy.max_project_bytes {
        Some(limit) => plan_over_budget(
            kept,
            inventory
                .bytes_without_research
                .saturating_sub(planned_bytes)
                .saturating_sub(limit),
        ),
        None => {
            let planned_output = conversations
                .iter()
                .map(|conversation| output_bytes(conversation.sessions()))
                .fold(0, u64::saturating_add);
            plan_output_removal(
                kept,
                all_output
                    .saturating_sub(planned_output)
                    .saturating_sub(MAX_UNUSED_OUTPUT_BYTES),
            )
        }
    };
    RemovalPlan {
        conversations: conversations
            .into_iter()
            .chain(over_budget.conversations)
            .collect(),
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

fn split_by_limit(
    mut conversations: Vec<Conversation>,
    limit: Option<u32>,
    is_expired: impl Fn(i64) -> bool,
) -> (Vec<Conversation>, Vec<Conversation>) {
    conversations.sort_by_key(|conversation| Reverse(conversation.last_used_ms()));
    let kept = conversations
        .iter()
        .take(limit.map_or(usize::MAX, |limit| limit as usize))
        .take_while(|conversation| !is_expired(conversation.last_used_ms()))
        .count();
    let removed = conversations.split_off(kept);
    (conversations, removed)
}

fn output_bytes<'a>(sessions: impl IntoIterator<Item = &'a StoredSession>) -> u64 {
    sessions
        .into_iter()
        .flat_map(|session| &session.spools)
        .map(|file| file.bytes)
        .fold(0, u64::saturating_add)
}

struct OutputTrim {
    files_by_position: BTreeMap<usize, Vec<SpoolFile>>,
    excess_bytes: u64,
}

fn trim_oldest_output(conversations: &[Conversation], excess_bytes: u64) -> OutputTrim {
    let mut spools: Vec<(usize, SpoolFile)> = conversations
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
    let mut files_by_position: BTreeMap<usize, Vec<SpoolFile>> = BTreeMap::new();
    for (position, file) in spools {
        files_by_position.entry(position).or_default().push(file);
    }
    OutputTrim {
        files_by_position,
        excess_bytes,
    }
}

fn plan_output_removal(conversations: Vec<Conversation>, excess_bytes: u64) -> RemovalPlan {
    let trim = trim_oldest_output(&conversations, excess_bytes);
    RemovalPlan {
        conversations: Vec::new(),
        spools: spool_trims(conversations, trim.files_by_position),
    }
}

fn spool_trims(
    conversations: Vec<Conversation>,
    mut files_by_position: BTreeMap<usize, Vec<SpoolFile>>,
) -> Vec<SpoolTrim> {
    conversations
        .into_iter()
        .enumerate()
        .filter_map(|(position, conversation)| {
            Some(SpoolTrim {
                files: files_by_position.remove(&position)?,
                conversation,
            })
        })
        .collect()
}

fn plan_over_budget(mut kept_newest_first: Vec<Conversation>, excess_bytes: u64) -> RemovalPlan {
    let OutputTrim {
        files_by_position,
        excess_bytes,
    } = trim_oldest_output(&kept_newest_first, excess_bytes);
    let (oldest, _) = take_until_freed(
        kept_newest_first.iter().enumerate().rev(),
        excess_bytes,
        |(position, conversation)| {
            let already_freed = files_by_position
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
        spools: spool_trims(kept_newest_first, files_by_position),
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
