use crate::{
    entry_tree::{EntryOrdinal, EntryTree},
    session_plan::SessionPlan,
    store::{SessionDatabase, TimestampMs},
};

use super::{
    Session,
    turn_loop::{LiveContexts, TurnLoopError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CopyScope {
    ActiveBranch { leaf: Option<EntryOrdinal> },
    FullTree,
}

pub(crate) async fn copy_open_session(
    source: &SessionDatabase,
    target: &SessionDatabase,
    scope: CopyScope,
    now: TimestampMs,
) -> Result<(), TurnLoopError> {
    let source_tree = EntryTree::new(source);
    let source_active_leaf = source_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    let (entries, target_leaf) = match scope {
        CopyScope::ActiveBranch { leaf } => {
            let leaf = match leaf {
                Some(leaf) => Some(leaf),
                None => source_active_leaf,
            };
            match leaf {
                Some(leaf) => {
                    if source_tree
                        .entry(leaf)
                        .await
                        .map_err(TurnLoopError::EntryTree)?
                        .is_none()
                    {
                        return Err(TurnLoopError::EntryTree(
                            crate::entry_tree::EntryTreeError::UnknownEntry { ordinal: leaf },
                        ));
                    }
                    let entries = source_tree
                        .branch_entries(leaf, None)
                        .await
                        .map_err(TurnLoopError::EntryTree)?;
                    (entries, Some(leaf))
                }
                None => (Vec::new(), None),
            }
        }
        CopyScope::FullTree => {
            let entries = source_tree
                .all_entries()
                .await
                .map_err(TurnLoopError::EntryTree)?;
            (entries, source_active_leaf)
        }
    };
    let metadata = Session::new(source)
        .metadata()
        .await
        .map_err(TurnLoopError::Session)?;
    let contexts = LiveContexts::new(source)
        .all()
        .await
        .map_err(TurnLoopError::LiveContext)?;
    let plan_entries = SessionPlan::new(source)
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let imported = EntryTree::new(target)
        .import_entries(&entries, target_leaf, now)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    LiveContexts::new(target)
        .import_contexts(&contexts, &imported.ordinals)
        .await
        .map_err(TurnLoopError::LiveContext)?;
    SessionPlan::new(target)
        .replace(plan_entries, now)
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let target_session = Session::new(target);
    if let Some(title) = metadata.title {
        target_session
            .set_title(&title, now)
            .await
            .map_err(TurnLoopError::Session)?;
    }
    if let Some(model) = metadata.model {
        target_session
            .set_model(&model, now)
            .await
            .map_err(TurnLoopError::Session)?;
    }
    Ok(())
}
