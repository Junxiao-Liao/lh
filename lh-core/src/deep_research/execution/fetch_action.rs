use std::sync::{Arc, atomic::Ordering};

use crate::{
    provider::ToolCall,
    tools::{ExecutionOutcome, ToolCallContext},
};

use crate::deep_research::{
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, acquire_in_flight, short_hash},
    passage_plan::canonicalize_url,
    retention::{RetainPassagesSpec, read_tool_body, retain_planned_passages},
    types::{SourceKind, SourceRecord, SourceStatus, StepRecord, StepState},
    web_contract::{FetchResponse, build_fetch_arguments, parse_fetch_response},
};

pub(in crate::deep_research) async fn run_fetch(
    ctx: &GatherContext<'_>,
    round: u32,
    raw_url: &str,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let canonical = canonicalize_url(raw_url);
    if ctx.store.source(&canonical).await?.is_some() {
        return Ok(());
    }
    let Some(guard) = acquire_in_flight(&ctx.shared, &canonical).await else {
        return Ok(());
    };
    let result = run_fetch_locked(ctx, round, raw_url, &canonical, outcome).await;
    guard.release();
    result
}

async fn run_fetch_locked(
    ctx: &GatherContext<'_>,
    round: u32,
    raw_url: &str,
    canonical: &str,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    if ctx.store.source(canonical).await?.is_some() {
        return Ok(());
    }
    let locator_hash = short_hash(canonical);
    let step_key = format!("fetch:{locator_hash}");
    if let Some(existing) = ctx.store.step(&step_key).await?
        && existing.state == StepState::Completed
    {
        return Ok(());
    }
    if !ctx.shared.try_reserve_round_fetch() {
        return Ok(());
    }
    let active_tools = ctx.shared.active_fetch_tools(ctx.fetch_tools);
    let Some(first_tool) = active_tools.first() else {
        outcome.failed_actions += 1;
        return Ok(());
    };
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    let mut last_tool = first_tool.clone();
    let mut used_calls = 0u32;

    for tool_name in active_tools {
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(());
        }
        if !ctx.shared.try_reserve_tool_call() {
            outcome.budget_capped = true;
            return Ok(());
        }
        used_calls += 1;
        last_tool = tool_name.clone();
        match attempt_fetch_with_tool(
            ctx,
            FetchAttemptSpec {
                round,
                raw_url,
                canonical,
                tool_name: &tool_name,
                step_key: &step_key,
                used_calls,
            },
            outcome,
        )
        .await?
        {
            FetchAttempt::Done => return Ok(()),
            FetchAttempt::Interrupted => {
                outcome.interrupted = true;
                return Ok(());
            }
            FetchAttempt::Retry { status, error } => {
                if status.is_some() {
                    last_status = status;
                }
                last_error = Some(error);
            }
        }
    }

    record_fetch_failure(
        ctx,
        FetchFailureSpec {
            round,
            raw_url,
            canonical,
            step_key,
            tool_name: last_tool,
            http_status: last_status,
            error: last_error,
            used_calls,
        },
    )
    .await?;
    outcome.failed_actions += 1;
    Ok(())
}

enum FetchAttempt {
    Done,
    Interrupted,
    Retry { status: Option<u16>, error: String },
}

struct FetchFailureSpec<'a> {
    round: u32,
    raw_url: &'a str,
    canonical: &'a str,
    step_key: String,
    tool_name: String,
    http_status: Option<u16>,
    error: Option<String>,
    used_calls: u32,
}

struct FetchAttemptSpec<'a> {
    round: u32,
    raw_url: &'a str,
    canonical: &'a str,
    tool_name: &'a str,
    step_key: &'a str,
    used_calls: u32,
}

async fn attempt_fetch_with_tool(
    ctx: &GatherContext<'_>,
    spec: FetchAttemptSpec<'_>,
    outcome: &mut GatherBatchOutcome,
) -> Result<FetchAttempt, DeepResearchError> {
    let FetchAttemptSpec {
        raw_url, tool_name, ..
    } = spec;
    let args = build_fetch_arguments(raw_url, None);
    let call = ToolCall {
        call_id: ctx.shared.next_call_id(ctx.run_id, "fetch"),
        tool_name: tool_name.to_owned(),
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
        return Ok(FetchAttempt::Interrupted);
    }
    if result.execution_outcome != ExecutionOutcome::Completed {
        ctx.shared.record_fetch_transient_failure(tool_name);
        let error = result
            .bounded_output
            .clone()
            .unwrap_or_else(|| format!("fetch tool {tool_name} failed"));
        return Ok(FetchAttempt::Retry {
            status: None,
            error,
        });
    }
    let body = read_tool_body(ctx.workspace_root, &result).await;
    let parsed = match parse_fetch_response(tool_name, &body) {
        Ok(parsed) => parsed,
        Err(error) => {
            ctx.shared.disable_fetch_tool(tool_name);
            return Ok(FetchAttempt::Retry {
                status: None,
                error: error.to_string(),
            });
        }
    };
    ctx.shared.reset_fetch_failures(tool_name);
    if !(200..300).contains(&parsed.status) || parsed.text.trim().is_empty() {
        return Ok(FetchAttempt::Retry {
            status: Some(parsed.status),
            error: format!("HTTP {} or empty body", parsed.status),
        });
    }
    record_fetch_success(ctx, &spec, tool_name, parsed, outcome).await?;
    Ok(FetchAttempt::Done)
}

async fn record_fetch_success(
    ctx: &GatherContext<'_>,
    spec: &FetchAttemptSpec<'_>,
    tool_name: &str,
    parsed: FetchResponse,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let FetchAttemptSpec {
        round,
        canonical,
        step_key,
        used_calls,
        ..
    } = *spec;
    let final_canonical = canonicalize_url(&parsed.final_url);
    let source = SourceRecord {
        canonical_locator: canonical.to_owned(),
        raw_locator: parsed.final_url.clone(),
        source_kind: SourceKind::WebFetch,
        tool_name: tool_name.to_owned(),
        title: parsed.title.clone(),
        status: SourceStatus::Fetched,
        http_status: Some(parsed.status),
        revision: None,
        error_detail: None,
        fetched_at: ctx.now,
    };
    ctx.store.upsert_source(&source).await?;
    if final_canonical != canonical {
        let alias = SourceRecord {
            canonical_locator: final_canonical,
            ..source.clone()
        };
        ctx.store.upsert_source(&alias).await?;
    }
    retain_planned_passages(
        ctx,
        RetainPassagesSpec {
            canonical,
            source_kind: SourceKind::WebFetch,
            title: parsed.title.clone(),
            text: &parsed.text,
            first_line: None,
        },
        outcome,
    )
    .await?;
    ctx.store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "fetch".to_owned(),
            round_index: round,
            state: StepState::Completed,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: used_calls,
            result_payload: Some(canonical.to_owned()),
            created_at: ctx.now,
        })
        .await?;
    outcome.succeeded_actions += 1;
    Ok(())
}

async fn record_fetch_failure(
    ctx: &GatherContext<'_>,
    spec: FetchFailureSpec<'_>,
) -> Result<(), DeepResearchError> {
    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: spec.canonical.to_owned(),
            raw_locator: spec.raw_url.to_owned(),
            source_kind: SourceKind::WebFetch,
            tool_name: spec.tool_name,
            title: None,
            status: SourceStatus::Failed,
            http_status: spec.http_status,
            revision: None,
            error_detail: spec.error.clone(),
            fetched_at: ctx.now,
        })
        .await?;
    ctx.store
        .record_step(&StepRecord {
            step_key: spec.step_key,
            phase: "fetch".to_owned(),
            round_index: spec.round,
            state: StepState::Failed,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: spec.used_calls,
            result_payload: spec.error,
            created_at: ctx.now,
        })
        .await?;
    Ok(())
}
