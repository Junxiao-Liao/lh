use std::path::Path;

use crate::tools::ToolResult;

use crate::deep_research::{
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext},
    passage_io::{read_passage_text, write_passage_file},
    passage_plan::{canonicalize_url, plan_passages},
    store::DeepResearchStore,
    types::{
        DeepResearchRunId, PassageId, PassageRecord, RetainedPassage, SourceKind, SourceRecord,
        SourceStatus,
    },
    web_contract::SearchHit,
};

pub(in crate::deep_research) async fn read_tool_body(
    workspace_root: &Path,
    result: &ToolResult,
) -> String {
    if let Some(file_ref) = &result.output_file {
        let full_path = crate::project_state::project_state_paths(workspace_root)
            .resolve_recorded_path(&file_ref.path);
        if let Ok(Ok(text)) =
            tokio::task::spawn_blocking(move || std::fs::read_to_string(&full_path)).await
        {
            return text;
        }
    }
    result.bounded_output.clone().unwrap_or_default()
}

async fn write_passage_file_async(
    workspace_root: &Path,
    run_id: &DeepResearchRunId,
    passage_id: &PassageId,
    text: String,
) -> Result<(), DeepResearchError> {
    let root = workspace_root.to_path_buf();
    let run_id = run_id.clone();
    let passage_id = passage_id.clone();
    let path_for_err = root.clone();
    tokio::task::spawn_blocking(move || write_passage_file(&root, &run_id, &passage_id, &text))
        .await
        .map_err(|error| DeepResearchError::Io {
            path: path_for_err,
            source: std::io::Error::other(error.to_string()),
        })?
}

pub(in crate::deep_research) struct RetainPassagesSpec<'a> {
    pub canonical: &'a str,
    pub source_kind: SourceKind,
    pub title: Option<String>,
    pub text: &'a str,
    pub first_line: Option<u64>,
}

pub(in crate::deep_research) async fn retain_planned_passages(
    ctx: &GatherContext<'_>,
    spec: RetainPassagesSpec<'_>,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let planned = plan_passages(
        ctx.run_id.as_str(),
        spec.canonical,
        spec.text,
        spec.first_line,
    );
    for passage in planned {
        write_passage_file_async(
            ctx.workspace_root,
            ctx.run_id,
            &passage.passage_id,
            passage.text,
        )
        .await?;
        let inserted = ctx
            .store
            .record_passage(&PassageRecord {
                passage_id: passage.passage_id,
                canonical_locator: spec.canonical.to_owned(),
                source_kind: spec.source_kind,
                title: spec.title.clone(),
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

pub(in crate::deep_research) async fn retain_hit_content(
    ctx: &GatherContext<'_>,
    hit: &SearchHit,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
    let Some(content) = hit
        .content
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    else {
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
    retain_planned_passages(
        ctx,
        RetainPassagesSpec {
            canonical: &canonical,
            source_kind: SourceKind::WebFetch,
            title: Some(hit.title.clone()),
            text: content,
            first_line: None,
        },
        outcome,
    )
    .await?;
    outcome.succeeded_actions += 1;
    Ok(())
}

pub(in crate::deep_research) async fn retain_snippet(
    ctx: &GatherContext<'_>,
    hit: &SearchHit,
    outcome: &mut GatherBatchOutcome,
) -> Result<(), DeepResearchError> {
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
    retain_planned_passages(
        ctx,
        RetainPassagesSpec {
            canonical: &canonical,
            source_kind: SourceKind::WebSnippet,
            title: Some(hit.title.clone()),
            text: &hit.snippet,
            first_line: None,
        },
        outcome,
    )
    .await
}

pub(in crate::deep_research) async fn load_retained_passages(
    workspace_root: &Path,
    store: &DeepResearchStore,
) -> Result<Vec<RetainedPassage>, DeepResearchError> {
    let records = store.passages().await?;
    let root = workspace_root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut retained = Vec::with_capacity(records.len());
        for record in records {
            if let Ok(text) = read_passage_text(&root, &record) {
                retained.push(RetainedPassage { record, text });
            }
        }
        retained
    })
    .await
    .map_err(|error| DeepResearchError::Io {
        path: workspace_root.to_path_buf(),
        source: std::io::Error::other(error.to_string()),
    })
}
