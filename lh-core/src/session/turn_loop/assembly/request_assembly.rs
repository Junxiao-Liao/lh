use std::sync::Arc;

use crate::{
    compaction::{estimate_entries, plan_mask},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    project_state::project_state_paths,
    provider::ModelRequest,
    request_construction::{
        ContextReport, ContextReportInput, UsageBaseline, assemble_context_report,
        conversation_messages,
    },
};

use crate::session::turn_loop::{
    compaction_pass, context_entries::context_entries, engine::SessionEngine, error::TurnLoopError,
    system_prefix::system_sections,
};

pub(in crate::session::turn_loop) async fn assemble_request_from_entries(
    engine: &SessionEngine,
    entries: &[MessageEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let system = system_sections(engine, context_start(entries)).await?;
    let messages = conversation_messages(
        entries,
        &engine.output_files,
        &project_state_paths(&engine.workspace_root),
        &plan_mask(entries),
    )
    .await
    .map_err(TurnLoopError::RequestConstruction)?;
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    Ok(ModelRequest {
        model,
        system: system.iter().map(|section| section.text.clone()).collect(),
        messages,
        tools: engine.tools.definitions(),
        thinking: engine.thinking_value(),
        ..Default::default()
    })
}

fn context_start(entries: &[MessageEntry]) -> Option<EntryOrdinal> {
    entries.first().map(|entry| entry.ordinal)
}

pub(in crate::session::turn_loop) async fn assemble_request(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
) -> Result<ModelRequest, TurnLoopError> {
    let entries = context_entries(engine, leaf).await?;
    assemble_request_from_entries(engine, &entries).await
}

pub(in crate::session::turn_loop) async fn build_context_report(
    engine: &SessionEngine,
) -> Result<ContextReport, TurnLoopError> {
    let leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    let entries = match leaf {
        Some(leaf) => context_entries(engine, leaf).await?,
        None => Arc::default(),
    };
    let request = assemble_request_from_entries(engine, &entries).await?;
    let system = system_sections(engine, context_start(&entries)).await?;
    let mut baseline = None;
    if let Some(row) = engine
        .usage
        .last_turn()
        .await
        .map_err(TurnLoopError::Session)?
        && let (Some(usage), Some(reported_leaf)) = (row.usage, row.leaf)
    {
        let last_summary = entries
            .iter()
            .rev()
            .find(|entry| entry.kind == EntryKind::CompactionSummary)
            .map(|entry| entry.ordinal);
        if last_summary.is_none_or(|summary| reported_leaf >= summary)
            && let Some(position) = entries
                .iter()
                .position(|entry| entry.ordinal == reported_leaf)
        {
            baseline = Some(UsageBaseline {
                reported: usage,
                trailing_estimate: estimate_entries(
                    entries.get(position + 1..).unwrap_or_default(),
                ),
            });
        }
    }
    let (window, _) = compaction_pass::model_window(engine).await;
    Ok(assemble_context_report(&ContextReportInput {
        request: &request,
        system: &system,
        baseline,
        window,
    }))
}
