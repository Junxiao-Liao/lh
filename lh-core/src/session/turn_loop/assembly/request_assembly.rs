use std::time::Instant;

use crate::{
    compaction::{MaskPlan, plan_mask},
    diagnostics::{Operation, record_named_operation},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    project_state::project_state_paths,
    provider::ModelRequest,
    request_construction::{
        ContextReport, ContextReportInput, assemble_context_report, conversation_messages,
    },
};

use crate::session::turn_loop::{
    compaction_pass,
    compaction_plan::usage_baseline,
    context_entries::{active_context_entries, context_entries},
    engine::SessionEngine,
    error::TurnLoopError,
    system_prefix::system_sections,
};

pub(in crate::session::turn_loop) async fn assemble_request_from_entries(
    engine: &SessionEngine,
    entries: &[MessageEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let system = system_sections(engine, context_start(entries)).await?;
    let mask = mask_of(entries);
    let changed_at = [
        summary_ordinal(entries),
        mask.changed_at(),
        engine.context_cache.reasoning_rejected_until(),
    ];
    let messages = conversation_messages(
        entries,
        &engine.output_files,
        &project_state_paths(&engine.workspace_root),
        &mask,
        changed_at.into_iter().max().flatten(),
    )
    .await
    .map_err(TurnLoopError::RequestConstruction)?;
    let model = engine
        .model
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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

pub(in crate::session::turn_loop) async fn masked_outputs(
    engine: &SessionEngine,
) -> Result<MaskPlan, TurnLoopError> {
    active_context_entries(engine)
        .await
        .map(|entries| mask_of(&entries))
}

fn mask_of(entries: &[MessageEntry]) -> MaskPlan {
    plan_mask(&entries.iter().collect::<Vec<_>>())
}

fn summary_ordinal(entries: &[MessageEntry]) -> Option<EntryOrdinal> {
    entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal)
}

fn context_start(entries: &[MessageEntry]) -> Option<EntryOrdinal> {
    entries.first().map(|entry| entry.ordinal)
}

pub(in crate::session::turn_loop) async fn assemble_request(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
) -> Result<ModelRequest, TurnLoopError> {
    let started = Instant::now();
    let entries = context_entries(engine, leaf).await?;
    let request = assemble_request_from_entries(engine, &entries).await;
    record_named_operation(
        Operation::ContextAssembly,
        None,
        Some(&engine.session_id),
        started.elapsed(),
        request.is_err(),
    );
    request
}

pub(in crate::session::turn_loop) async fn build_context_report(
    engine: &SessionEngine,
) -> Result<ContextReport, TurnLoopError> {
    let entries = active_context_entries(engine).await?;
    let request = assemble_request_from_entries(engine, &entries).await?;
    let system = system_sections(engine, context_start(&entries)).await?;
    let last_turn = engine
        .usage
        .last_turn()
        .await
        .map_err(TurnLoopError::Session)?
        .and_then(|row| row.usage.zip(row.leaf));
    let baseline = usage_baseline(&entries, last_turn);
    let (window, _) = compaction_pass::model_window(engine).await;
    Ok(assemble_context_report(&ContextReportInput {
        request: &request,
        system: &system,
        baseline,
        window,
    }))
}
