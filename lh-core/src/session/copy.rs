use crate::{
    entry_tree::EntryTree,
    session_plan::SessionPlan,
    store::{SessionDatabase, TimestampMs},
};

use super::{
    Session,
    title::copied_title,
    turn_loop::{LiveContexts, TurnLoopError},
};

pub(crate) async fn copy_open_session(
    source: &SessionDatabase,
    target: &SessionDatabase,
    now: TimestampMs,
) -> Result<(), TurnLoopError> {
    let source_tree = EntryTree::new(source);
    let source_active_leaf = source_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    let entries = source_tree
        .all_entries()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    let target_leaf = source_active_leaf;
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
            .set_title(&copied_title(&title), now)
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
