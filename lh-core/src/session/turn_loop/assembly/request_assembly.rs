use std::sync::Mutex;

use crate::{
    compaction::{MaskPlan, estimate_entries, plan_mask},
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, MessageEntry},
    project_memory::MemoryIndex,
    project_state::project_state_paths,
    provider::ModelRequest,
    request_construction::{
        ContextReport, PrefixSections, UsageBaseline, assemble_context_report, build_from_entries,
        render_mcp_section, render_skills_section,
    },
    session_plan::PlanEntry,
    skills,
};

use crate::session::turn_loop::{compaction_pass, engine::SessionEngine, error::TurnLoopError};

struct CachedBranch {
    start: EntryOrdinal,
    leaf: EntryOrdinal,
    entries: Vec<MessageEntry>,
}

#[derive(Default)]
struct CacheInner {
    branch: Option<CachedBranch>,
    memory: Option<MemoryIndex>,
    skills_section: Option<Option<String>>,
}

#[derive(Default)]
pub(in crate::session::turn_loop) struct SessionContextCache {
    inner: Mutex<CacheInner>,
}

impl SessionContextCache {
    pub(in crate::session::turn_loop) fn new() -> Self {
        Self::default()
    }

    pub(in crate::session::turn_loop) fn push_entry(&self, entry: MessageEntry) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(branch) = &mut inner.branch {
            if entry.parent == Some(branch.leaf) {
                branch.leaf = entry.ordinal;
                branch.entries.push(entry);
            } else {
                inner.branch = None;
            }
        }
    }

    pub(in crate::session::turn_loop) fn invalidate_branch(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .branch = None;
    }

    pub(in crate::session::turn_loop) fn invalidate_memory(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .memory = None;
    }

    pub(in crate::session::turn_loop) fn invalidate_prefix(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.memory = None;
        inner.skills_section = None;
    }

    fn get_branch(&self, start: EntryOrdinal, leaf: EntryOrdinal) -> Option<Vec<MessageEntry>> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let branch = inner.branch.as_ref()?;
        if branch.start == start && branch.leaf == leaf {
            Some(branch.entries.clone())
        } else {
            None
        }
    }

    fn set_branch(&self, start: EntryOrdinal, leaf: EntryOrdinal, entries: Vec<MessageEntry>) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .branch = Some(CachedBranch {
            start,
            leaf,
            entries,
        });
    }

    fn get_memory(&self) -> Option<MemoryIndex> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .memory
            .clone()
    }

    fn set_memory(&self, memory: MemoryIndex) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .memory = Some(memory);
    }

    fn get_skills_section(&self) -> Option<Option<String>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .skills_section
            .clone()
    }

    fn set_skills_section(&self, section: Option<String>) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .skills_section = Some(section);
    }
}

pub(in crate::session::turn_loop) async fn chain_entries(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    if let Some(entries) = engine.context_cache.get_branch(start, leaf) {
        return Ok(entries);
    }
    let entries = engine
        .entry_tree
        .branch_entries(leaf, Some(start))
        .await
        .map_err(TurnLoopError::EntryTree)?;
    engine
        .context_cache
        .set_branch(start, leaf, entries.clone());
    Ok(entries)
}

pub(in crate::session::turn_loop) async fn chain_root(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
) -> Result<EntryOrdinal, TurnLoopError> {
    let entries = entry_tree
        .branch_entries(leaf, None)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    Ok(entries.first().map_or(leaf, |entry| entry.ordinal))
}

async fn cached_memory(engine: &SessionEngine) -> MemoryIndex {
    if let Some(memory) = engine.context_cache.get_memory() {
        return memory;
    }
    let memory = engine.memory.index().await.unwrap_or_default();
    engine.context_cache.set_memory(memory.clone());
    memory
}

async fn cached_skills_section(engine: &SessionEngine) -> Option<String> {
    if engine.child_prompt.is_some() {
        return None;
    }
    if let Some(section) = engine.context_cache.get_skills_section() {
        return section;
    }
    let workspace_root = engine.workspace_root.clone();
    let current_dir = engine.current_dir.clone();
    let extension_home = engine.extension_home.clone();
    let section = tokio::task::spawn_blocking(move || {
        let catalog = skills::discover(
            &workspace_root,
            current_dir.as_deref(),
            extension_home.as_deref(),
        );
        (!catalog.is_empty()).then(|| render_skills_section(&catalog))
    })
    .await
    .ok()
    .flatten();
    engine.context_cache.set_skills_section(section.clone());
    section
}

async fn cached_mcp_section(engine: &SessionEngine) -> Option<String> {
    if engine.child_prompt.is_some() || !engine.mcp_active {
        return None;
    }
    let manager = engine.mcp_manager.as_ref()?;
    let (servers, tools) = manager.cached_catalog().await;
    render_mcp_section(&servers, &tools)
}

pub(in crate::session::turn_loop) async fn assemble_request_from_entries(
    engine: &SessionEngine,
    entries: &[MessageEntry],
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let mask: MaskPlan = plan_mask(entries);
    let memory = cached_memory(engine).await;
    let skills_section = cached_skills_section(engine).await;
    let mcp_section = cached_mcp_section(engine).await;
    let sections = PrefixSections {
        extra_system_sections: &engine.extra_system_sections,
        skills: skills_section.as_deref(),
        mcp: mcp_section.as_deref(),
        memory: &memory,
        plan,
        agent_prompt: engine.child_prompt.as_deref(),
    };
    let mut request = build_from_entries(
        entries,
        &engine.output_files,
        &project_state_paths(&engine.workspace_root),
        &sections,
        &mask,
    )
    .await
    .map_err(TurnLoopError::RequestConstruction)?;
    request.model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    request.thinking = engine.thinking_value();
    request.tools = engine.tools.definitions();
    Ok(request)
}

pub(in crate::session::turn_loop) async fn assemble_request(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let entries = chain_entries(engine, leaf, start).await?;
    assemble_request_from_entries(engine, &entries, plan).await
}

pub(in crate::session::turn_loop) async fn build_context_report(
    engine: &SessionEngine,
) -> Result<ContextReport, TurnLoopError> {
    let leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    let plan = engine
        .plan
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let memory = cached_memory(engine).await;
    let skills_section = cached_skills_section(engine).await;
    let skills_present = skills_section.is_some();
    let mcp_present = cached_mcp_section(engine).await.is_some();
    let start = engine
        .live_contexts
        .open_live_context()
        .await
        .map_err(TurnLoopError::LiveContext)?
        .map_or(EntryOrdinal(0), |open| open.start_entry);
    let entries = match leaf {
        Some(leaf) => chain_entries(engine, leaf, start).await?,
        None => Vec::new(),
    };
    let request = assemble_request_from_entries(engine, &entries, &plan).await?;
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
    Ok(assemble_context_report(
        &crate::request_construction::ContextReportInput {
            request: &request,
            acp_system_section_count: engine.extra_system_sections.len(),
            skills_present,
            mcp_present,
            memory_present: engine.child_prompt.is_none() && !memory.is_empty(),
            plan_present: engine.child_prompt.is_none() && !plan.is_empty(),
            agent_prompt_present: engine.child_prompt.is_some(),
            baseline,
            window,
        },
    ))
}
