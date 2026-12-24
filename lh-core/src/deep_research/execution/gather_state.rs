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
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    session_events::ToolProgress,
    store::TimestampMs,
    tools::{Approver, OutputRecorder, ToolRegistry},
};

use crate::deep_research::{
    error::DeepResearchError,
    fetch_action::run_fetch,
    passage_plan::canonicalize_url,
    read_action::run_read,
    response_parse::GatherReply,
    retention::{retain_hit_content, retain_snippet},
    search_action::run_search,
    store::DeepResearchStore,
    types::DeepResearchRunId,
    web_contract::SearchHit,
};

const TRANSIENT_DISABLE_THRESHOLD: u32 = 3;

pub(in crate::deep_research) struct SharedGatherState {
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
    pub(in crate::deep_research) fn new(
        initial_tool_calls: u32,
        max_tool_calls: u32,
        max_fetches_per_round: usize,
    ) -> Self {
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

    pub(in crate::deep_research) fn reset_round_fetches(&self) {
        self.fetches_this_round.store(0, Ordering::Relaxed);
    }

    pub(in crate::deep_research) fn active_search_tools(
        &self,
        configured: &[String],
    ) -> Vec<String> {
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

    pub(in crate::deep_research) fn active_fetch_tools(
        &self,
        configured: &[String],
    ) -> Vec<String> {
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

    pub(in crate::deep_research) fn disable_search_tool(&self, name: &str) {
        self.unavailable_search
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name.to_owned());
    }

    pub(in crate::deep_research) fn record_search_transient_failure(&self, name: &str) {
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

    pub(in crate::deep_research) fn reset_search_failures(&self, name: &str) {
        self.search_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }

    pub(in crate::deep_research) fn disable_fetch_tool(&self, name: &str) {
        self.unavailable_fetch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name.to_owned());
    }

    pub(in crate::deep_research) fn record_fetch_transient_failure(&self, name: &str) {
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

    pub(in crate::deep_research) fn reset_fetch_failures(&self, name: &str) {
        self.fetch_failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }

    pub(in crate::deep_research) fn try_reserve_tool_call(&self) -> bool {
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

    pub(in crate::deep_research) fn try_reserve_round_fetch(&self) -> bool {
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

    pub(in crate::deep_research) fn next_call_id(
        &self,
        run_id: &DeepResearchRunId,
        prefix: &str,
    ) -> String {
        let seq = self.call_counter.fetch_add(1, Ordering::Relaxed);
        format!("{}-{prefix}-{seq}", run_id.as_str())
    }
}

pub(in crate::deep_research) struct InFlightGuard {
    shared: Arc<SharedGatherState>,
    locator: String,
    notify: Arc<Notify>,
    released: bool,
}

impl InFlightGuard {
    fn release_inner(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        {
            let mut map = self
                .shared
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            map.remove(&self.locator);
        }
        self.notify.notify_waiters();
    }

    pub(in crate::deep_research) fn release(mut self) {
        self.release_inner();
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.release_inner();
    }
}

pub(in crate::deep_research) async fn acquire_in_flight(
    shared: &Arc<SharedGatherState>,
    locator: &str,
) -> Option<InFlightGuard> {
    let notify = {
        let mut map = shared
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = map.get(locator) {
            Arc::clone(existing)
        } else {
            let notify = Arc::new(Notify::new());
            map.insert(locator.to_owned(), Arc::clone(&notify));
            return Some(InFlightGuard {
                shared: Arc::clone(shared),
                locator: locator.to_owned(),
                notify,
                released: false,
            });
        }
    };
    let notified = notify.notified();
    tokio::pin!(notified);
    if notified.as_mut().enable() {
        return None;
    }
    let still_in_flight = {
        let map = shared
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.get(locator)
            .is_some_and(|current| Arc::ptr_eq(current, &notify))
    };
    if still_in_flight {
        notified.await;
    }
    None
}

pub(in crate::deep_research) struct GatherContext<'a> {
    pub workspace_root: &'a Path,
    pub run_id: &'a DeepResearchRunId,
    pub store: &'a DeepResearchStore,
    pub tools: &'a ToolRegistry,
    pub approver: Approver<'a>,
    pub output: &'a OutputRecorder,
    pub progress: ToolProgress,
    pub call_entry: EntryOrdinal,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub search_tools: &'a [String],
    pub fetch_tools: &'a [String],
    pub shared: Arc<SharedGatherState>,
    pub now: TimestampMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::deep_research) struct GatherBatchOutcome {
    pub new_passages: usize,
    pub failed_actions: usize,
    pub succeeded_actions: usize,
    pub interrupted: bool,
    pub budget_capped: bool,
}

pub(in crate::deep_research) async fn execute_gather_actions(
    ctx: &GatherContext<'_>,
    round: u32,
    gap_id: &str,
    plan: &GatherReply,
) -> Result<GatherBatchOutcome, DeepResearchError> {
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
            Box::pin(run_fetch(ctx, round, &url, &mut outcome)).await?;
        } else if let Some(hit) = maybe_hit {
            retain_snippet(ctx, &hit, &mut outcome).await?;
        }
        if outcome.interrupted || outcome.budget_capped {
            return Ok(outcome);
        }
    }

    Ok(outcome)
}

pub(in crate::deep_research) fn short_hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
