use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
};

use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::{
    entry_tree::EntryOrdinal,
    provider::ToolCall,
    session_events::ToolProgress,
    store::TimestampMs,
    tools::{Approver, ExecutionOutcome, OutputRecorder, ToolCallContext, ToolRegistry, ToolResult},
};

use super::{
    error::ResearchError,
    passage_io::write_passage_file,
    passage_plan::{canonicalize_url, canonicalize_workspace_locator, plan_passages},
    response_parse::{GatherReply, ReadAction, SearchAction},
    store::ResearchStore,
    types::{
        PassageRecord, ResearchRunId, SourceKind, SourceRecord, SourceStatus, StepRecord, StepState,
    },
    web_contract::{
        SearchHit, build_fetch_arguments, build_read_arguments, build_search_arguments,
        extract_read_result, parse_fetch_response, parse_search_response,
    },
};

const TRANSIENT_DISABLE_THRESHOLD: u32 = 3;

pub struct SharedGatherState {
    in_flight: Mutex<HashMap<String, Arc<Notify>>>,
    unavailable_search: Mutex<HashSet<String>>,
    unavailable_fetch: Mutex<HashSet<String>>,
    search_failures: Mutex<HashMap<String, u32>>,
    fetch_failures: Mutex<HashMap<String, u32>>,
    tool_calls_used: AtomicU32,
    max_tool_calls: u32,
    fetches_this_round: AtomicUsize,
    max_fetches_per_round: usize,
    call_counter: AtomicU32,
}

impl SharedGatherState {
    pub fn new(initial_tool_calls: u32, max_tool_calls: u32, max_fetches_per_round: usize) -> Self {
        Self {
            in_flight: Mutex::new(HashMap::new()),
            unavailable_search: Mutex::new(HashSet::new()),
            unavailable_fetch: Mutex::new(HashSet::new()),
            search_failures: Mutex::new(HashMap::new()),
            fetch_failures: Mutex::new(HashMap::new()),
            tool_calls_used: AtomicU32::new(initial_tool_calls),
            max_tool_calls,
            fetches_this_round: AtomicUsize::new(0),
            max_fetches_per_round,
            call_counter: AtomicU32::new(1),
        }
    }

    pub fn reset_round_fetches(&self) {
        self.fetches_this_round.store(0, Ordering::Relaxed);
    }

    pub fn active_search_tools(&self, configured: &[String]) -> Vec<String> {
        let disabled = self
            .unavailable_search
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        configured
            .iter()
            .filter(|name| !disabled.contains(*name))
            .cloned()
            .collect()
    }

    pub fn active_fetch_tools(&self, configured: &[String]) -> Vec<String> {
        let disabled = self
            .unavailable_fetch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        configured
            .iter()
            .filter(|name| !disabled.contains(*name))
            .cloned()
            .collect()
    }

    fn disable_search_tool(&self, name: &str) {
        self.unavailable_search
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name.to_owned());
    }

    fn record_search_transient_failure(&self, name: &str) {
        let mut failures = self
            .search_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = failures.entry(name.to_owned()).or_insert(0);
        *count += 1;
        if *count >= TRANSIENT_DISABLE_THRESHOLD {
            drop(failures);
            self.disable_search_tool(name);
        }
    }

    fn reset_search_failures(&self, name: &str) {
        self.search_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }

    fn disable_fetch_tool(&self, name: &str) {
        self.unavailable_fetch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name.to_owned());
    }

    fn record_fetch_transient_failure(&self, name: &str) {
        let mut failures = self
            .fetch_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = failures.entry(name.to_owned()).or_insert(0);
        *count += 1;
        if *count >= TRANSIENT_DISABLE_THRESHOLD {
            drop(failures);
            self.disable_fetch_tool(name);
        }
    }

    fn reset_fetch_failures(&self, name: &str) {
        self.fetch_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }

    fn try_reserve_tool_call(&self) -> bool {
        let mut current = self.tool_calls_used.load(Ordering::Relaxed);
        loop {
            if current >= self.max_tool_calls {
                return false;
            }
            match self.tool_calls_used.compare_exchange(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(next) => current = next,
            }
        }
    }

    fn try_reserve_round_fetch(&self) -> bool {
        let mut current = self.fetches_this_round.load(Ordering::Relaxed);
        loop {
            if current >= self.max_fetches_per_round {
                return false;
            }
            match self.fetches_this_round.compare_exchange(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(next) => current = next,
            }
        }
    }

    fn next_call_id(&self, run_id: &ResearchRunId, prefix: &str) -> String {
        let seq = self.call_counter.fetch_add(1, Ordering::Relaxed);
        format!("{}-{prefix}-{seq}", run_id.as_str())
    }
}

pub struct GatherContext<'a> {
    pub workspace_root: &'a Path,
    pub run_id: &'a ResearchRunId,
    pub store: &'a ResearchStore,
    pub tools: &'a ToolRegistry,
    pub approver: Approver<'a>,
    pub output: &'a OutputRecorder,
    pub progress: ToolProgress,
    pub call_entry: EntryOrdinal,
    pub interrupt: &'a AtomicBool,
    pub search_tools: &'a [String],
    pub fetch_tools: &'a [String],
    pub shared: &'a SharedGatherState,
    pub now: TimestampMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GatherBatchOutcome {
    pub new_passages: usize,
    pub failed_actions: usize,
    pub succeeded_actions: usize,
    pub interrupted: bool,
    pub budget_capped: bool,
}

pub async fn execute_gather_actions(
    ctx: &GatherContext<'_>,
    round: u32,
    gap_id: &str,
    plan: &GatherReply,
) -> Result<GatherBatchOutcome, ResearchError> {
    let mut outcome = GatherBatchOutcome::default();
    let mut candidate_urls: Vec<(String, Option<SearchHit>)> = Vec::new();
    let mut seen_candidates = HashSet::new();

    for url in &plan.fetches {
        let canonical = canonicalize_url(url);
        if seen_candidates.insert(canonical) {
            candidate_urls.push((url.clone(), None));
        }
    }

    for search in &plan.searches {
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(outcome);
        }
        let hits = run_search(ctx, round, gap_id, search, &mut outcome).await?;
        for hit in hits {
            let canonical = canonicalize_url(&hit.url);
            if seen_candidates.insert(canonical) {
                candidate_urls.push((hit.url.clone(), Some(hit)));
            }
        }
        if outcome.interrupted || outcome.budget_capped {
            return Ok(outcome);
        }
    }

    for read in &plan.reads {
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(outcome);
        }
        run_read(ctx, round, read, &mut outcome).await?;
        if outcome.interrupted || outcome.budget_capped {
            return Ok(outcome);
        }
    }

    let has_fetch_backends = !ctx.fetch_tools.is_empty();
    for (url, maybe_hit) in candidate_urls {
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(outcome);
        }
        if let Some(hit) = &maybe_hit
            && hit
                .content
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        {
            retain_hit_content(ctx, hit, &mut outcome).await?;
        } else if has_fetch_backends {
            run_fetch(ctx, round, &url, &mut outcome).await?;
        } else if let Some(hit) = maybe_hit {
            retain_snippet(ctx, &hit, &mut outcome).await?;
        }
        if outcome.interrupted || outcome.budget_capped {
            return Ok(outcome);
        }
    }

    Ok(outcome)
}

async fn run_search(
    ctx: &GatherContext<'_>,
    round: u32,
    gap_id: &str,
    search: &SearchAction,
    outcome: &mut GatherBatchOutcome,
) -> Result<Vec<SearchHit>, ResearchError> {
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
        let args = build_search_arguments(&search.query, search.limit.clamp(1, 20), search.scope.as_deref());
        let call = ToolCall {
            call_id: ctx.shared.next_call_id(ctx.run_id, "search"),
            tool_name: tool_name.clone(),
            arguments: args.to_string(),
        };
        let tool_ctx = ToolCallContext {
            call_entry: ctx.call_entry,
            now: ctx.now,
            interrupt: Arc::new(AtomicBool::new(ctx.interrupt.load(Ordering::Relaxed))),
            approval: ctx.approver,
            output: ctx.output,
            progress: ctx.progress.clone(),
        };
        let result = ctx.tools.execute(&call, &tool_ctx).await;
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(merged);
        }
        if result.execution_outcome != ExecutionOutcome::Completed {
            ctx.shared.record_search_transient_failure(&tool_name);
            ctx.store
                .record_step(&StepRecord {
                    step_key,
                    phase: "search".to_owned(),
                    round_index: round,
                    state: StepState::Failed,
                    tokens_spent: 0,
                    tokens_estimated: false,
                    tool_calls: 1,
                    result_payload: result.bounded_output.clone(),
                    created_at: ctx.now,
                })
                .await?;
            continue;
        }
        let body = read_tool_body(ctx.workspace_root, &result);
        match parse_search_response(&tool_name, &body) {
            Ok(parsed) => {
                ctx.shared.reset_search_failures(&tool_name);
                any_success = true;
                outcome.succeeded_actions += 1;
                let payload = serde_json::to_string(&parsed.results).ok();
                ctx.store
                    .record_step(&StepRecord {
                        step_key,
                        phase: "search".to_owned(),
                        round_index: round,
                        state: StepState::Completed,
                        tokens_spent: 0,
                        tokens_estimated: false,
                        tool_calls: 1,
                        result_payload: payload,
                        created_at: ctx.now,
                    })
                    .await?;
                for hit in parsed.results {
                    if seen_urls.insert(canonicalize_url(&hit.url)) {
                        merged.push(hit);
                    }
                }
            }
            Err(error) => {
                ctx.shared.disable_search_tool(&tool_name);
                ctx.store
                    .record_step(&StepRecord {
                        step_key,
                        phase: "search".to_owned(),
                        round_index: round,
                        state: StepState::Failed,
                        tokens_spent: 0,
                        tokens_estimated: false,
                        tool_calls: 1,
                        result_payload: Some(error.to_string()),
                        created_at: ctx.now,
                    })
                    .await?;
            }
        }
    }
    if !any_success {
        outcome.failed_actions += 1;
    }
    Ok(merged)
}

async fn run_fetch(
    ctx: &GatherContext<'_>,
    round: u32,
    raw_url: &str,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), ResearchError> {
    let canonical = canonicalize_url(raw_url);
    if ctx.store.source(&canonical).await?.is_some() {
        return Ok(());
    }
    let Some(guard) = acquire_in_flight(ctx.shared, &canonical).await else {
        return Ok(());
    };
    let result = run_fetch_locked(ctx, round, raw_url, &canonical, outcome).await;
    guard.release(ctx.shared);
    result
}

async fn run_fetch_locked(
    ctx: &GatherContext<'_>,
    round: u32,
    raw_url: &str,
    canonical: &str,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), ResearchError> {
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
    if active_tools.is_empty() {
        outcome.failed_actions += 1;
        return Ok(());
    }
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    let mut last_tool = active_tools[0].clone();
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
        let args = build_fetch_arguments(raw_url, None);
        let call = ToolCall {
            call_id: ctx.shared.next_call_id(ctx.run_id, "fetch"),
            tool_name: tool_name.clone(),
            arguments: args.to_string(),
        };
        let tool_ctx = ToolCallContext {
            call_entry: ctx.call_entry,
            now: ctx.now,
            interrupt: Arc::new(AtomicBool::new(ctx.interrupt.load(Ordering::Relaxed))),
            approval: ctx.approver,
            output: ctx.output,
            progress: ctx.progress.clone(),
        };
        let result = ctx.tools.execute(&call, &tool_ctx).await;
        if ctx.interrupt.load(Ordering::Relaxed) {
            outcome.interrupted = true;
            return Ok(());
        }
        if result.execution_outcome != ExecutionOutcome::Completed {
            ctx.shared.record_fetch_transient_failure(&tool_name);
            last_error = Some(
                result
                    .bounded_output
                    .clone()
                    .unwrap_or_else(|| format!("fetch tool {tool_name} failed")),
            );
            continue;
        }
        let body = read_tool_body(ctx.workspace_root, &result);
        match parse_fetch_response(&tool_name, &body) {
            Ok(parsed) => {
                ctx.shared.reset_fetch_failures(&tool_name);
                if !(200..300).contains(&parsed.status) || parsed.text.trim().is_empty() {
                    last_status = Some(parsed.status);
                    last_error = Some(format!("HTTP {} or empty body", parsed.status));
                    continue;
                }
                let final_canonical = canonicalize_url(&parsed.final_url);
                let source = SourceRecord {
                    canonical_locator: canonical.to_owned(),
                    raw_locator: parsed.final_url.clone(),
                    source_kind: SourceKind::WebFetch,
                    tool_name: tool_name.clone(),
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
                let planned = plan_passages(ctx.run_id.as_str(), canonical, &parsed.text, None);
                for passage in planned {
                    write_passage_file(
                        ctx.workspace_root,
                        ctx.run_id,
                        &passage.passage_id,
                        &passage.text,
                    )?;
                    let inserted = ctx
                        .store
                        .record_passage(&PassageRecord {
                            passage_id: passage.passage_id,
                            canonical_locator: canonical.to_owned(),
                            source_kind: SourceKind::WebFetch,
                            title: parsed.title.clone(),
                            excerpt_span: passage.excerpt_span,
                            byte_len: passage.byte_len,
                            file_rel_path: passage.file_rel_path,
                            created_at: ctx.now,
                        })
                        .await?;
                    if inserted {
                        outcome.new_passages += 1;
                    }
                }
                ctx.store
                    .record_step(&StepRecord {
                        step_key,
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
                return Ok(());
            }
            Err(error) => {
                ctx.shared.disable_fetch_tool(&tool_name);
                last_error = Some(error.to_string());
            }
        }
    }

    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: canonical.to_owned(),
            raw_locator: raw_url.to_owned(),
            source_kind: SourceKind::WebFetch,
            tool_name: last_tool,
            title: None,
            status: SourceStatus::Failed,
            http_status: last_status,
            revision: None,
            error_detail: last_error.clone(),
            fetched_at: ctx.now,
        })
        .await?;
    ctx.store
        .record_step(&StepRecord {
            step_key,
            phase: "fetch".to_owned(),
            round_index: round,
            state: StepState::Failed,
            tokens_spent: 0,
            tokens_estimated: false,
            tool_calls: used_calls,
            result_payload: last_error,
            created_at: ctx.now,
        })
        .await?;
    outcome.failed_actions += 1;
    Ok(())
}

async fn retain_hit_content(
    ctx: &GatherContext<'_>,
    hit: &SearchHit,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), ResearchError> {
    let Some(content) = hit.content.as_deref().filter(|text| !text.trim().is_empty()) else {
        return Ok(());
    };
    let canonical = canonicalize_url(&hit.url);
    if ctx.store.source(&canonical).await?.is_some() {
        return Ok(());
    }
    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: canonical.clone(),
            raw_locator: hit.url.clone(),
            source_kind: SourceKind::WebFetch,
            tool_name: "search".to_owned(),
            title: Some(hit.title.clone()),
            status: SourceStatus::Fetched,
            http_status: None,
            revision: None,
            error_detail: None,
            fetched_at: ctx.now,
        })
        .await?;
    let planned = plan_passages(ctx.run_id.as_str(), &canonical, content, None);
    for passage in planned {
        write_passage_file(
            ctx.workspace_root,
            ctx.run_id,
            &passage.passage_id,
            &passage.text,
        )?;
        let inserted = ctx
            .store
            .record_passage(&PassageRecord {
                passage_id: passage.passage_id,
                canonical_locator: canonical.clone(),
                source_kind: SourceKind::WebFetch,
                title: Some(hit.title.clone()),
                excerpt_span: passage.excerpt_span,
                byte_len: passage.byte_len,
                file_rel_path: passage.file_rel_path,
                created_at: ctx.now,
            })
            .await?;
        if inserted {
            outcome.new_passages += 1;
        }
    }
    outcome.succeeded_actions += 1;
    Ok(())
}

async fn retain_snippet(
    ctx: &GatherContext<'_>,
    hit: &SearchHit,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), ResearchError> {
    let canonical = canonicalize_url(&hit.url);
    if ctx.store.source(&canonical).await?.is_some() {
        return Ok(());
    }
    if hit.snippet.trim().is_empty() {
        return Ok(());
    }
    ctx.store
        .upsert_source(&SourceRecord {
            canonical_locator: canonical.clone(),
            raw_locator: hit.url.clone(),
            source_kind: SourceKind::WebSnippet,
            tool_name: "search".to_owned(),
            title: Some(hit.title.clone()),
            status: SourceStatus::Fetched,
            http_status: None,
            revision: None,
            error_detail: None,
            fetched_at: ctx.now,
        })
        .await?;
    let planned = plan_passages(ctx.run_id.as_str(), &canonical, &hit.snippet, None);
    for passage in planned {
        write_passage_file(
            ctx.workspace_root,
            ctx.run_id,
            &passage.passage_id,
            &passage.text,
        )?;
        let inserted = ctx
            .store
            .record_passage(&PassageRecord {
                passage_id: passage.passage_id,
                canonical_locator: canonical.clone(),
                source_kind: SourceKind::WebSnippet,
                title: Some(hit.title.clone()),
                excerpt_span: passage.excerpt_span,
                byte_len: passage.byte_len,
                file_rel_path: passage.file_rel_path,
                created_at: ctx.now,
            })
            .await?;
        if inserted {
            outcome.new_passages += 1;
        }
    }
    Ok(())
}

async fn run_read(
    ctx: &GatherContext<'_>,
    round: u32,
    read: &ReadAction,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), ResearchError> {
    let key_input = format!(
        "{}|{:?}|{:?}",
        read.path.trim(),
        read.offset,
        read.limit
    );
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
        interrupt: Arc::new(AtomicBool::new(ctx.interrupt.load(Ordering::Relaxed))),
        approval: ctx.approver,
        output: ctx.output,
        progress: ctx.progress.clone(),
    };
    let result = ctx.tools.execute(&call, &tool_ctx).await;
    if ctx.interrupt.load(Ordering::Relaxed) {
        outcome.interrupted = true;
        return Ok(());
    }
    let body = read_tool_body(ctx.workspace_root, &result);
    match extract_read_result(&read.path, &result, body) {
        Ok(extracted) => {
            let canonical =
                canonicalize_workspace_locator(&extracted.path, extracted.revision.as_deref());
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
            let planned = plan_passages(
                ctx.run_id.as_str(),
                &canonical,
                &extracted.text,
                extracted.first_line,
            );
            for passage in planned {
                write_passage_file(
                    ctx.workspace_root,
                    ctx.run_id,
                    &passage.passage_id,
                    &passage.text,
                )?;
                let inserted = ctx
                    .store
                    .record_passage(&PassageRecord {
                        passage_id: passage.passage_id,
                        canonical_locator: canonical.clone(),
                        source_kind: SourceKind::WorkspaceRead,
                        title: Some(extracted.path.clone()),
                        excerpt_span: passage.excerpt_span,
                        byte_len: passage.byte_len,
                        file_rel_path: passage.file_rel_path,
                        created_at: ctx.now,
                    })
                    .await?;
                if inserted {
                    outcome.new_passages += 1;
                }
            }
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
        }
        Err(detail) => {
            let canonical = canonicalize_workspace_locator(&read.path, None);
            ctx.store
                .upsert_source(&SourceRecord {
                    canonical_locator: canonical,
                    raw_locator: read.path.clone(),
                    source_kind: SourceKind::WorkspaceRead,
                    tool_name: "read".to_owned(),
                    title: Some(read.path.clone()),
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
        }
    }
    Ok(())
}

fn read_tool_body(workspace_root: &Path, result: &ToolResult) -> String {
    if let Some(file_ref) = &result.output_file {
        let full_path = workspace_root.join(&file_ref.path);
        if let Ok(text) = std::fs::read_to_string(&full_path) {
            return text;
        }
    }
    result.bounded_output.clone().unwrap_or_default()
}

struct InFlightGuard {
    locator: String,
    notify: Arc<Notify>,
}

impl InFlightGuard {
    fn release(self, shared: &SharedGatherState) {
        let mut map = shared
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.remove(&self.locator);
        self.notify.notify_waiters();
    }
}

async fn acquire_in_flight(shared: &SharedGatherState, locator: &str) -> Option<InFlightGuard> {
    loop {
        let waiter = {
            let mut map = shared
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(existing) = map.get(locator) {
                Some(Arc::clone(existing))
            } else {
                let notify = Arc::new(Notify::new());
                map.insert(locator.to_owned(), Arc::clone(&notify));
                return Some(InFlightGuard {
                    locator: locator.to_owned(),
                    notify,
                });
            }
        };
        if let Some(notify) = waiter {
            notify.notified().await;
            return None;
        }
    }
}

pub(super) fn short_hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    format!(
        "{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}
