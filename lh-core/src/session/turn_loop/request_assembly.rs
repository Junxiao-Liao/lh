use std::sync::Mutex;

use crate::{
    agents::catalog_entries,
    compaction::{MaskPlan, estimate_entries, plan_mask},
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, MessageEntry},
    project_memory::MemoryIndex,
    provider::ModelRequest,
    request_construction::{
        ContextReport, PrefixSections, UsageBaseline, assemble_context_report, build_from_entries,
        render_catalog_section, render_memory_section, render_plan_section, render_skills_section,
    },
    session_plan::PlanEntry,
    skills,
};

use super::{compaction_pass, engine::SessionEngine, error::TurnLoopError};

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
pub(super) struct SessionContextCache {
    inner: Mutex<CacheInner>,
}

impl SessionContextCache {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn push_entry(&self, entry: MessageEntry) {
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

    pub(super) fn invalidate_branch(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .branch = None;
    }

    pub(super) fn invalidate_memory(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .memory = None;
    }

    pub(super) fn invalidate_prefix(&self) {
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

pub(super) async fn chain_entries(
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

pub(super) async fn chain_root(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
) -> Result<EntryOrdinal, TurnLoopError> {
    let entries = entry_tree
        .branch_entries(leaf, None)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    Ok(entries.first().map(|entry| entry.ordinal).unwrap_or(leaf))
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

pub(super) async fn assemble_request_from_entries(
    engine: &SessionEngine,
    entries: &[MessageEntry],
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let mask: MaskPlan = plan_mask(entries);
    let memory = cached_memory(engine).await;
    let skills_section = cached_skills_section(engine).await;
    let catalog = if engine.child_prompt.is_none() {
        Some(render_catalog_section(&catalog_entries(
            &engine.configuration.get(),
        )))
    } else {
        None
    };
    let sections = PrefixSections {
        skills: skills_section.as_deref(),
        memory: &memory,
        plan,
        catalog: catalog.as_deref(),
        agent_prompt: engine.child_prompt.as_deref(),
    };
    let mut request = build_from_entries(
        entries,
        &engine.output_files,
        &engine.workspace_root,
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
    request.tools = (*engine.tool_definitions).clone();
    Ok(request)
}

pub(super) async fn assemble_request(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let entries = chain_entries(engine, leaf, start).await?;
    assemble_request_from_entries(engine, &entries, plan).await
}

pub(super) async fn build_context_report(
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
    let memory = engine.memory.index().await.unwrap_or_default();
    let skills_section = if engine.child_prompt.is_none() {
        let workspace_root = engine.workspace_root.clone();
        let current_dir = engine.current_dir.clone();
        let extension_home = engine.extension_home.clone();
        tokio::task::spawn_blocking(move || {
            let catalog = skills::discover(
                &workspace_root,
                current_dir.as_deref(),
                extension_home.as_deref(),
            );
            (!catalog.is_empty()).then(|| render_skills_section(&catalog))
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    let skills_present = skills_section.is_some();
    let start = engine
        .live_contexts
        .open_live_context()
        .await
        .map_err(TurnLoopError::LiveContext)?
        .map(|open| open.start_entry)
        .unwrap_or(EntryOrdinal(0));
    let entries = match leaf {
        Some(leaf) => chain_entries(engine, leaf, start).await?,
        None => Vec::new(),
    };
    let request = match leaf {
        Some(_) => assemble_request_from_entries(engine, &entries, &plan).await?,
        None => {
            let mut system = Vec::new();
            if let Some(prompt) = &engine.child_prompt {
                system.push(prompt.clone());
            } else {
                if let Some(skills_text) = &skills_section {
                    system.push(skills_text.clone());
                }
                if !memory.is_empty() {
                    system.push(render_memory_section(&memory));
                }
                if !plan.is_empty() {
                    system.push(render_plan_section(&plan));
                }
                system.push(render_catalog_section(&catalog_entries(
                    &engine.configuration.get(),
                )));
            }
            ModelRequest {
                model: engine
                    .model
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone(),
                thinking: engine.thinking_value(),
                system,
                tools: (*engine.tool_definitions).clone(),
                ..Default::default()
            }
        }
    };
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
                trailing_estimate: estimate_entries(&entries[position + 1..]),
            });
        }
    }
    let (window, _) = compaction_pass::model_window(engine).await;
    Ok(assemble_context_report(
        &request,
        skills_present,
        engine.child_prompt.is_none() && !memory.is_empty(),
        engine.child_prompt.is_none() && !plan.is_empty(),
        engine.child_prompt.is_none(),
        engine.child_prompt.is_some(),
        baseline,
        window,
    ))
}
