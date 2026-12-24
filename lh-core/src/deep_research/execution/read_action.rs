use std::sync::{Arc, atomic::Ordering};

use crate::{provider::ToolCall, tools::ToolCallContext};

use crate::deep_research::{
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, short_hash},
    passage_plan::canonicalize_workspace_locator,
    response_parse::ReadAction,
    retention::{RetainPassagesSpec, read_tool_body, retain_planned_passages},
    types::{SourceKind, SourceRecord, SourceStatus, StepRecord, StepState},
    web_contract::{ReadExtraction, build_read_arguments, extract_read_result},
};

pub(in crate::deep_research) async fn run_read(
    ctx: &GatherContext<'_>,
    round: u32,
    read: &ReadAction,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let key_input = format!("{}|{:?}|{:?}", read.path.trim(), read.offset, read.limit);
    let step_key = format!("read:{}", short_hash(&key_input));
    if let Some(existing) = ctx.store.step(&step_key).await?
        && existing.state == StepState::Completed
    {
        return Ok(());
    }
    if !ctx.shared.try_reserve_tool_call() {
        outcome.budget_capped = true;
        return Ok(());
    }
    let args = build_read_arguments(&read.path, read.offset, read.limit);
    let call = ToolCall {
        call_id: ctx.shared.next_call_id(ctx.run_id, "read"),
        tool_name: "read".to_owned(),
        arguments: args.to_string(),
    };
    let tool_ctx = ToolCallContext {
        call_entry: ctx.call_entry,
        now: ctx.now,
        interrupt: Arc::clone(&ctx.interrupt),
        cancel: ctx.cancel.child_token(),
        approval: ctx.approver,
        output: ctx.output,
        progress: ctx.progress.clone(),
    };
    let result = ctx.tools.execute(&call, &tool_ctx).await;
    if ctx.interrupt.load(Ordering::Relaxed) {
        outcome.interrupted = true;
        return Ok(());
    }
    let body = read_tool_body(ctx.workspace_root, &result).await;
    match extract_read_result(&read.path, &result, body) {
        Ok(extracted) => {
            record_read_success(ctx, round, step_key, extracted, outcome).await?;
        }
        Err(detail) => {
            record_read_failure(ctx, round, step_key, &read.path, detail, outcome).await?;
        }
    }
    Ok(())
}

async fn record_read_success(
    ctx: &GatherContext<'_>,
    round: u32,
    step_key: String,
    extracted: ReadExtraction,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let canonical = canonicalize_workspace_locator(&extracted.path, extracted.revision.as_deref());
    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: canonical.clone(),
            raw_locator: extracted.path.clone(),
            source_kind: SourceKind::WorkspaceRead,
            tool_name: "read".to_owned(),
            title: Some(extracted.path.clone()),
            status: SourceStatus::Fetched,
            http_status: None,
            revision: extracted.revision.clone(),
            error_detail: None,
            fetched_at: ctx.now,
        })
        .await?;
    retain_planned_passages(
        ctx,
        RetainPassagesSpec {
            canonical: &canonical,
            source_kind: SourceKind::WorkspaceRead,
            title: Some(extracted.path.clone()),
            text: &extracted.text,
            first_line: extracted.first_line,
        },
        outcome,
    )
    .await?;
    ctx.store
        .record_step(&StepRecord {
            step_key,
            phase: "read".to_owned(),
            round_index: round,
            state: StepState::Completed,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: 1,
            result_payload: Some(canonical),
            created_at: ctx.now,
        })
        .await?;
    outcome.succeeded_actions += 1;
    Ok(())
}

async fn record_read_failure(
    ctx: &GatherContext<'_>,
    round: u32,
    step_key: String,
    path: &str,
    detail: String,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let canonical = canonicalize_workspace_locator(path, None);
    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: canonical,
            raw_locator: path.to_owned(),
            source_kind: SourceKind::WorkspaceRead,
            tool_name: "read".to_owned(),
            title: Some(path.to_owned()),
            status: SourceStatus::Failed,
            http_status: None,
            revision: None,
            error_detail: Some(detail.clone()),
            fetched_at: ctx.now,
        })
        .await?;
    ctx.store
        .record_step(&StepRecord {
            step_key,
            phase: "read".to_owned(),
            round_index: round,
            state: StepState::Failed,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: 1,
            result_payload: Some(detail),
            created_at: ctx.now,
        })
        .await?;
    outcome.failed_actions += 1;
    Ok(())
}
