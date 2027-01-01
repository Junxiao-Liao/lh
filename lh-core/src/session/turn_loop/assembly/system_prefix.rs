use std::sync::Arc;

use crate::{
    entry_tree::EntryOrdinal,
    mcp::McpServerConfig,
    request_construction::{
        SystemSection, SystemSources, render_mcp_section, render_skills_section,
        render_system_sections,
    },
    session::turn_loop::{engine::SessionEngine, error::TurnLoopError},
    skills::{self, SkillSource},
};

#[derive(Clone)]
pub(super) struct SystemPrefix {
    context_start: Option<EntryOrdinal>,
    current_date: String,
    sources: PrefixSources,
    sources_checked: bool,
    sections: Arc<Vec<SystemSection>>,
}

#[derive(Clone, PartialEq, Eq)]
struct PrefixSources {
    skills: Option<String>,
    mcp_servers: Vec<McpServerConfig>,
}

pub(super) async fn system_sections(
    engine: &SessionEngine,
    context_start: Option<EntryOrdinal>,
) -> Result<Arc<Vec<SystemSection>>, TurnLoopError> {
    let current = engine
        .context_cache
        .system_prefix()
        .filter(|prefix| prefix.context_start == context_start);
    if let Some(prefix) = &current
        && prefix.sources_checked
    {
        return Ok(Arc::clone(&prefix.sections));
    }
    let sources = read_sources(engine).await;
    let (current_date, sections) = match current {
        Some(prefix) if prefix.sources == sources => (prefix.current_date, prefix.sections),
        Some(prefix) => {
            let sections = Arc::new(render_sections(engine, &prefix.current_date, &sources).await?);
            (prefix.current_date, sections)
        }
        None => {
            let current_date = current_local_date();
            let sections = Arc::new(render_sections(engine, &current_date, &sources).await?);
            (current_date, sections)
        }
    };
    engine.context_cache.store_system_prefix(SystemPrefix {
        context_start,
        current_date,
        sources,
        sources_checked: true,
        sections: Arc::clone(&sections),
    });
    Ok(sections)
}

pub(in crate::session::turn_loop) fn check_prefix_sources_again(engine: &SessionEngine) {
    engine.context_cache.update_system_prefix(|prefix| {
        prefix.sources_checked = false;
    });
}

async fn read_sources(engine: &SessionEngine) -> PrefixSources {
    PrefixSources {
        skills: read_skills(engine).await,
        mcp_servers: match &engine.mcp_manager {
            Some(manager) if shows_mcp_servers(engine) => {
                manager.list_enabled_servers().await.unwrap_or_default()
            }
            _ => Vec::new(),
        },
    }
}

async fn render_sections(
    engine: &SessionEngine,
    current_date: &str,
    sources: &PrefixSources,
) -> Result<Vec<SystemSection>, TurnLoopError> {
    let is_child = engine.child_prompt.is_some();
    let mcp = match &engine.mcp_manager {
        Some(manager) if shows_mcp_servers(engine) => {
            let (servers, tools) = manager.cached_catalog().await;
            render_mcp_section(&servers, &tools)
        }
        _ => None,
    };
    let plan = if is_child {
        Vec::new()
    } else {
        engine
            .plan
            .entries()
            .await
            .map_err(TurnLoopError::SessionPlan)?
    };
    Ok(render_system_sections(&SystemSources {
        current_date,
        agent_prompt: engine.child_prompt.as_deref(),
        client_sections: &engine.extra_system_sections,
        skills: sources.skills.as_deref(),
        mcp: mcp.as_deref(),
        plan: &plan,
    }))
}

fn current_local_date() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn shows_mcp_servers(engine: &SessionEngine) -> bool {
    engine.child_prompt.is_none() && engine.mcp_active
}

const WORKFLOW_AUTHORING: &str = "workflow-authoring";

async fn read_skills(engine: &SessionEngine) -> Option<String> {
    if engine.child_prompt.is_some() {
        return None;
    }
    let workspace_root = engine.workspace_root.clone();
    let current_dir = engine.current_dir.clone();
    let extension_home = engine.extension_home.clone();
    let runs_workflows = engine.children.is_some();
    tokio::task::spawn_blocking(move || {
        let mut catalog = skills::discover(
            &workspace_root,
            current_dir.as_deref(),
            extension_home.as_deref(),
        );
        catalog.summaries.retain(|skill| {
            runs_workflows
                || skill.source != SkillSource::Builtin
                || skill.name != WORKFLOW_AUTHORING
        });
        (!catalog.is_empty()).then(|| render_skills_section(&catalog))
    })
    .await
    .ok()
    .flatten()
}
