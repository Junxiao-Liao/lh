use std::sync::Arc;

use crate::{
    compaction::{MaskPlan, estimate_entries, plan_mask},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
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

use crate::session::turn_loop::{
    compaction_pass, context_entries::context_entries, engine::SessionEngine, error::TurnLoopError,
};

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
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let entries = context_entries(engine, leaf).await?;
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
    let entries = match leaf {
        Some(leaf) => context_entries(engine, leaf).await?,
        None => Arc::default(),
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
