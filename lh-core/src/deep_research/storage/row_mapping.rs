use crate::store::SessionId;

use crate::deep_research::{
    error::DeepResearchError,
    orm::{
        DeepResearchGapRow, DeepResearchPassageRow, DeepResearchRunRow, DeepResearchSourceRow,
        DeepResearchStepRow,
    },
    types::{
        DeepResearchRunId, DeepResearchRunRecord, GapRecord, PassageId, PassageRecord, SourceKind,
        SourceRecord, StepRecord,
    },
};

pub(in crate::deep_research) fn run_from_row(
    row: DeepResearchRunRow,
    outline: Vec<String>,
) -> Result<DeepResearchRunRecord, DeepResearchError> {
    Ok(DeepResearchRunRecord {
        run_id: DeepResearchRunId::new(row.run_id)?,
        question: row.question,
        depth: row.depth.into(),
        parent_session_id: row.parent_session_id.map(SessionId::new).transpose()?,
        context_brief: row.context_brief,
        parallel: row.parallel,
        token_budget: row.token_budget.max(0) as u64,
        reserve_percent: row.reserve_percent.clamp(0, 50) as u8,
        max_rounds: row.max_rounds.max(0) as u32,
        max_parallel_scouts: row.max_parallel_scouts.max(1) as usize,
        max_fetches_per_round: row.max_fetches_per_round.max(1) as usize,
        max_tool_calls: row.max_tool_calls.max(1) as u32,
        max_no_progress: row.max_no_progress.max(1) as u32,
        max_failed_attempts: row.max_failed_attempts.max(1) as u32,
        state: row.state.into(),
        stop_reason: row.stop_reason.map(Into::into),
        failure_reason: row.failure_reason,
        current_round: row.current_round.max(0) as u32,
        consecutive_no_progress: row.consecutive_no_progress.max(0) as u32,
        consecutive_failures: row.consecutive_failures.max(0) as u32,
        outline,
        report_markdown: row.report_markdown,
        report_json: row.report_json,
        created_at: row.created_at_ms,
        updated_at: row.updated_at_ms,
        ended_at: row.ended_at_ms,
    })
}

pub(in crate::deep_research) fn gap_from_row(row: DeepResearchGapRow) -> GapRecord {
    GapRecord {
        gap_id: row.gap_id,
        description: row.description,
        priority: row.priority.max(0) as u32,
        status: row.status.into(),
        evidence_summary: row.evidence_summary,
        created_round: row.created_round.max(0) as u32,
        updated_round: row.updated_round.max(0) as u32,
    }
}

pub(in crate::deep_research) fn source_from_row(row: DeepResearchSourceRow) -> SourceRecord {
    SourceRecord {
        canonical_locator: row.canonical_locator,
        raw_locator: row.raw_locator,
        source_kind: row.source_kind.into(),
        tool_name: row.tool_name,
        title: row.title,
        status: row.status.into(),
        http_status: row.http_status.and_then(|value| u16::try_from(value).ok()),
        revision: row.revision,
        error_detail: row.error_detail,
        fetched_at: row.fetched_at_ms,
    }
}

pub(in crate::deep_research) fn passage_from_row(
    row: DeepResearchPassageRow,
    source: Option<&SourceRecord>,
) -> Result<PassageRecord, DeepResearchError> {
    let source_kind = source.map_or(SourceKind::WebFetch, |s| s.source_kind);
    let title = source.and_then(|s| s.title.clone());
    Ok(PassageRecord {
        passage_id: PassageId::new(row.passage_id)?,
        canonical_locator: row.canonical_locator,
        source_kind,
        title,
        excerpt_span: row.excerpt_span,
        byte_len: row.byte_len.max(0) as u64,
        file_rel_path: row.file_rel_path,
        created_at: row.created_at_ms,
    })
}

pub(in crate::deep_research) fn step_from_row(row: DeepResearchStepRow) -> StepRecord {
    StepRecord {
        step_key: row.step_key,
        phase: row.phase,
        round_index: row.round_index.max(0) as u32,
        state: row.state.into(),
        tokens_spent: row.tokens_spent.max(0) as u64,
        tokens_estimated: row.tokens_estimated,
        tool_calls: row.tool_calls.max(0) as u32,
        result_payload: row.result_payload,
        created_at: row.created_at_ms,
    }
}
