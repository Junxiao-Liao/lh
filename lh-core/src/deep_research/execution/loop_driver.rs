use rust_i18n::t;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, atomic::Ordering},
};

use crate::{
    entry_tree::EntryOrdinal,
    session_events::{StopReason, ToolProgress},
    tools::{Approver, OutputRecorder, ToolRegistry},
};

use crate::deep_research::{
    budget::BudgetSnapshot,
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, SharedGatherState},
    response_parse::ReflectReply,
    stages::{StageContext, run_reflect_step, run_scout_batch},
    telemetry::{current_budget, emit_event},
    types::{DeepResearchRunRecord, GapRecord, GapStatus},
};

const MAX_NEW_GAPS_PER_ROUND: usize = 2;

pub(in crate::deep_research) struct ExplorationTools<'a> {
    pub tools: &'a ToolRegistry,
    pub approver: Approver<'a>,
    pub output: &'a OutputRecorder,
    pub call_entry: EntryOrdinal,
    pub search_tools: &'a [String],
    pub fetch_tools: &'a [String],
}

#[derive(Default)]
struct RoundGatherSummary {
    new_passages: usize,
    succeeded: usize,
    failed: usize,
    interrupted: bool,
    budget_capped: bool,
}

struct GapDeltaPlan {
    upserts: Vec<GapRecord>,
    resolved_count: usize,
    stop_unanswerable: bool,
}

fn decide_pre_round_stop(
    gaps: &[GapRecord],
    budget: BudgetSnapshot,
    run_record: &DeepResearchRunRecord,
) -> Option<StopReason> {
    let has_open = gaps.iter().any(|gap| gap.status == GapStatus::Open);
    if !has_open {
        let any_unanswerable = gaps.iter().any(|gap| gap.status == GapStatus::Unanswerable);
        let any_answered = gaps.iter().any(|gap| gap.status == GapStatus::Answered);
        return Some(if any_unanswerable && !any_answered {
            StopReason::Unanswerable
        } else {
            StopReason::AnsweredGaps
        });
    }
    if budget.exploration_exhausted() || run_record.current_round >= run_record.max_rounds {
        return Some(StopReason::BudgetExhausted);
    }
    if run_record.consecutive_failures >= run_record.max_failed_attempts {
        return Some(StopReason::FailedAttempts);
    }
    if run_record.consecutive_no_progress >= run_record.max_no_progress {
        return Some(StopReason::DiminishingReturns);
    }
    None
}

fn summarize_gather_outcomes(outcomes: &[GatherBatchOutcome]) -> RoundGatherSummary {
    let mut summary = RoundGatherSummary::default();
    for outcome in outcomes {
        summary.new_passages += outcome.new_passages;
        summary.succeeded += outcome.succeeded_actions;
        summary.failed += outcome.failed_actions;
        summary.interrupted |= outcome.interrupted;
        summary.budget_capped |= outcome.budget_capped;
    }
    summary
}

fn mark_dirty(dirty_seen: &mut HashSet<String>, dirty_order: &mut Vec<String>, id: &str) {
    if dirty_seen.insert(id.to_owned()) {
        dirty_order.push(id.to_owned());
    }
}

fn plan_gap_deltas(
    existing_gaps: Vec<GapRecord>,
    reflect: &ReflectReply,
    round: u32,
) -> GapDeltaPlan {
    let mut gaps_by_id: HashMap<String, GapRecord> = existing_gaps
        .into_iter()
        .map(|gap| (gap.gap_id.clone(), gap))
        .collect();
    let mut dirty_order: Vec<String> = Vec::new();
    let mut dirty_seen: HashSet<String> = HashSet::new();

    let mut resolved_count = 0usize;
    for answered_id in &reflect.answered_gap_ids {
        if let Some(gap) = gaps_by_id.get_mut(answered_id)
            && gap.status == GapStatus::Open
        {
            gap.status = GapStatus::Answered;
            gap.updated_round = round;
            if let Some(note) = reflect.gap_notes.get(answered_id) {
                gap.evidence_summary = Some(note.clone());
            }
            mark_dirty(&mut dirty_seen, &mut dirty_order, answered_id);
            resolved_count += 1;
        }
    }
    for (gap_id, note) in &reflect.gap_notes {
        if let Some(gap) = gaps_by_id.get_mut(gap_id)
            && gap.evidence_summary.as_deref() != Some(note.as_str())
        {
            gap.evidence_summary = Some(note.clone());
            gap.updated_round = round;
            mark_dirty(&mut dirty_seen, &mut dirty_order, gap_id);
        }
    }
    if reflect.unanswerable {
        let open_ids: Vec<String> = gaps_by_id
            .values()
            .filter(|gap| gap.status == GapStatus::Open)
            .map(|gap| gap.gap_id.clone())
            .collect();
        for id in open_ids {
            if let Some(gap) = gaps_by_id.get_mut(&id) {
                gap.status = GapStatus::Unanswerable;
                gap.updated_round = round;
                mark_dirty(&mut dirty_seen, &mut dirty_order, &id);
            }
        }
        let upserts = dirty_order
            .into_iter()
            .filter_map(|id| gaps_by_id.remove(&id))
            .collect();
        return GapDeltaPlan {
            upserts,
            resolved_count,
            stop_unanswerable: true,
        };
    }
    for new_gap in reflect.new_gaps.iter().take(MAX_NEW_GAPS_PER_ROUND) {
        if !new_gap.id.trim().is_empty()
            && !new_gap.description.trim().is_empty()
            && !gaps_by_id.contains_key(&new_gap.id)
        {
            let record = GapRecord {
                gap_id: new_gap.id.clone(),
                description: new_gap.description.clone(),
                priority: new_gap.priority,
                status: GapStatus::Open,
                evidence_summary: None,
                created_round: round,
                updated_round: round,
            };
            let id = record.gap_id.clone();
            gaps_by_id.insert(id.clone(), record);
            mark_dirty(&mut dirty_seen, &mut dirty_order, &id);
        }
    }
    let upserts = dirty_order
        .into_iter()
        .filter_map(|id| gaps_by_id.remove(&id))
        .collect();
    GapDeltaPlan {
        upserts,
        resolved_count,
        stop_unanswerable: false,
    }
}

pub(in crate::deep_research) async fn run_exploration_loop(
    stage: &StageContext<'_>,
    run_record: &mut DeepResearchRunRecord,
    tools: &ExplorationTools<'_>,
) -> Result<StopReason, DeepResearchError> {
    let initial_budget = current_budget(stage.store, run_record).await?;
    let shared_gather = Arc::new(SharedGatherState::new(
        initial_budget.tool_calls,
        run_record.max_tool_calls,
        run_record.max_fetches_per_round,
    ));

    loop {
        if let Some(reason) =
            run_exploration_round(stage, run_record, tools, &shared_gather).await?
        {
            return Ok(reason);
        }
    }
}

async fn run_exploration_round(
    stage: &StageContext<'_>,
    run_record: &mut DeepResearchRunRecord,
    tools: &ExplorationTools<'_>,
    shared_gather: &Arc<SharedGatherState>,
) -> Result<Option<StopReason>, DeepResearchError> {
    if stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }
    let gaps = stage.store.gaps().await?;
    let budget = current_budget(stage.store, run_record).await?;
    if let Some(reason) = decide_pre_round_stop(&gaps, budget, run_record) {
        return Ok(Some(reason));
    }

    let open_gaps: Vec<GapRecord> = gaps
        .into_iter()
        .filter(|gap| gap.status == GapStatus::Open)
        .collect();
    let round = run_record.current_round + 1;
    shared_gather.reset_round_fetches();
    emit_round_phase(
        stage,
        run_record,
        crate::deep_research::strings::PHASE_GATHER,
        round,
    )
    .await?;

    let scout_count = if run_record.parallel {
        run_record.max_parallel_scouts.min(open_gaps.len()).max(1)
    } else {
        1
    };
    let batch_gaps: Vec<GapRecord> = open_gaps.into_iter().take(scout_count).collect();
    let gather_ctx = build_gather_context(stage, run_record, tools, shared_gather);
    let outcomes = Box::pin(run_scout_batch(
        stage,
        &gather_ctx,
        run_record,
        round,
        &batch_gaps,
    ))
    .await?;
    let summary = summarize_gather_outcomes(&outcomes);
    if summary.interrupted || stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }

    let after_gather_budget = current_budget(stage.store, run_record).await?;
    if summary.budget_capped || after_gather_budget.exploration_exhausted() {
        persist_round_progress(stage, run_record, round).await?;
        return Ok(Some(StopReason::BudgetExhausted));
    }

    emit_round_phase(
        stage,
        run_record,
        crate::deep_research::strings::PHASE_REFLECT,
        round,
    )
    .await?;
    let reflect_result = Box::pin(run_reflect_step(
        stage,
        run_record,
        round,
        after_gather_budget,
    ))
    .await?;
    if stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }

    let delta = plan_gap_deltas(stage.store.gaps().await?, &reflect_result, round);
    for gap in &delta.upserts {
        stage.store.upsert_gap(gap).await?;
    }
    if delta.stop_unanswerable {
        persist_round_progress(stage, run_record, round).await?;
        return Ok(Some(StopReason::Unanswerable));
    }

    if summary.failed > 0 && summary.succeeded == 0 && summary.new_passages == 0 {
        run_record.consecutive_failures += 1;
    } else {
        run_record.consecutive_failures = 0;
    }
    if summary.new_passages == 0 && delta.resolved_count == 0 {
        run_record.consecutive_no_progress += 1;
    } else {
        run_record.consecutive_no_progress = 0;
    }
    persist_round_progress(stage, run_record, round).await?;
    Ok(None)
}

async fn emit_round_phase(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    phase_key: &str,
    round: u32,
) -> Result<(), DeepResearchError> {
    emit_event(
        stage.events,
        stage.store,
        run_record,
        Some(t!(phase_key, round = round.to_string()).as_ref()),
        false,
    )
    .await
}

async fn persist_round_progress(
    stage: &StageContext<'_>,
    run_record: &mut DeepResearchRunRecord,
    round: u32,
) -> Result<(), DeepResearchError> {
    run_record.current_round = round;
    run_record.updated_at = stage.now;
    stage.store.update_run(run_record).await
}

fn build_gather_context<'a>(
    stage: &'a StageContext<'a>,
    run_record: &'a DeepResearchRunRecord,
    tools: &'a ExplorationTools<'a>,
    shared_gather: &Arc<SharedGatherState>,
) -> GatherContext<'a> {
    GatherContext {
        workspace_root: stage.workspace_root,
        run_id: &run_record.run_id,
        store: stage.store,
        tools: tools.tools,
        approver: tools.approver,
        output: tools.output,
        progress: ToolProgress::new(
            Arc::clone(stage.events),
            format!("deep-research-{}", run_record.run_id.as_str()),
        ),
        call_entry: tools.call_entry,
        interrupt: Arc::clone(stage.interrupt),
        cancel: stage.cancel.child_token(),
        search_tools: tools.search_tools,
        fetch_tools: tools.fetch_tools,
        shared: Arc::clone(shared_gather),
        now: stage.now,
    }
}
