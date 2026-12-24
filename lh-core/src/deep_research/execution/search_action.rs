use std::{
    collections::HashSet,
    sync::{Arc, atomic::Ordering},
};

use crate::{
    provider::ToolCall,
    tools::{ExecutionOutcome, ToolCallContext},
};

use crate::deep_research::{
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, short_hash},
    passage_plan::canonicalize_url,
    response_parse::SearchAction,
    retention::read_tool_body,
    types::{StepRecord, StepState},
    web_contract::{SearchHit, build_search_arguments, parse_search_response},
};

pub(in crate::deep_research) async fn run_search(
    ctx: &GatherContext<'_>,
    round: u32,
    gap_id: &str,
    search: &SearchAction,
    outcome: &mut GatherBatchOutcome,
) -> Result<Vec<SearchHit>, DeepResearchError> {
    let active_tools = ctx.shared.active_search_tools(ctx.search_tools);
    if active_tools.is_empty() {
        outcome.failed_actions += 1;
        return Ok(Vec::new());
    }
    let query_hash = short_hash(&format!(
        "{}|{}|{}",
        search.query,
        search.scope.as_deref().unwrap_or(""),
        search.limit
    ));
    let mut merged = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut any_success = false;
    for tool_name in active_tools {
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(merged);
        }
        let step_key = format!("round:{round}:gap:{gap_id}:search:{tool_name}:{query_hash}");
        if let Some(existing) = ctx.store.step(&step_key).await?
            && existing.state == StepState::Completed
        {
            if let Some(payload) = existing.result_payload.as_deref()
                && let Ok(hits) = serde_json::from_str::<Vec<SearchHit>>(payload)
            {
                any_success = true;
                for hit in hits {
                    if seen_urls.insert(canonicalize_url(&hit.url)) {
                        merged.push(hit);
                    }
                }
            }
            continue;
        }
        if !ctx.shared.try_reserve_tool_call() {
            outcome.budget_capped = true;
            return Ok(merged);
        }
        let step_outcome =
            run_single_search_tool(ctx, round, &tool_name, step_key, search, outcome).await?;
        match step_outcome {
            SearchToolOutcome::Interrupted => {
                outcome.interrupted = true;
                return Ok(merged);
            }
            SearchToolOutcome::Failed => {}
            SearchToolOutcome::Hits(hits) => {
                any_success = true;
                for hit in hits {
                    if seen_urls.insert(canonicalize_url(&hit.url)) {
                        merged.push(hit);
                    }
                }
            }
        }
    }
    if !any_success {
        outcome.failed_actions += 1;
    }
    Ok(merged)
}

enum SearchToolOutcome {
    Interrupted,
    Failed,
    Hits(Vec<SearchHit>),
}

async fn run_single_search_tool(
    ctx: &GatherContext<'_>,
    round: u32,
    tool_name: &str,
    step_key: String,
    search: &SearchAction,
    outcome: &mut GatherBatchOutcome,
) -> Result<SearchToolOutcome, DeepResearchError> {
    let args = build_search_arguments(
        &search.query,
        search.limit.clamp(1, 20),
        search.scope.as_deref(),
    );
    let call = ToolCall {
        call_id: ctx.shared.next_call_id(ctx.run_id, "search"),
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
        return Ok(SearchToolOutcome::Interrupted);
    }
    if result.execution_outcome != ExecutionOutcome::Completed {
        ctx.shared.record_search_transient_failure(tool_name);
        record_search_step(
            ctx,
            round,
            step_key,
            StepState::Failed,
            result.bounded_output.clone(),
        )
        .await?;
        return Ok(SearchToolOutcome::Failed);
    }
    let body = read_tool_body(ctx.workspace_root, &result).await;
    match parse_search_response(tool_name, &body) {
        Ok(parsed) => {
            ctx.shared.reset_search_failures(tool_name);
            outcome.succeeded_actions += 1;
            let payload = serde_json::to_string(&parsed.results).ok();
            record_search_step(ctx, round, step_key, StepState::Completed, payload).await?;
            Ok(SearchToolOutcome::Hits(parsed.results))
        }
        Err(error) => {
            ctx.shared.disable_search_tool(tool_name);
            record_search_step(
                ctx,
                round,
                step_key,
                StepState::Failed,
                Some(error.to_string()),
            )
            .await?;
            Ok(SearchToolOutcome::Failed)
        }
    }
}

async fn record_search_step(
    ctx: &GatherContext<'_>,
    round: u32,
    step_key: String,
    state: StepState,
    result_payload: Option<String>,
) -> Result<(), DeepResearchError> {
    ctx.store
        .record_step(&StepRecord {
            step_key,
            phase: "search".to_owned(),
            round_index: round,
            state,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: 1,
            result_payload,
            created_at: ctx.now,
        })
        .await
}
