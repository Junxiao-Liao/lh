use rust_i18n::t;

use crate::{
    project_memory::{MemoryEntry, SearchMatch},
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ServedFile, ToolResult,
    },
};

use super::strings::{
    MEMORY_FORGOTTEN, MEMORY_MORE_MATCHES, MEMORY_NO_MATCHES, MEMORY_SAVED, MEMORY_UPDATED,
};

pub(super) fn saved(call: &ToolCall, entry: &MemoryEntry) -> ToolResult {
    committed(
        call,
        entry.path.clone(),
        t!(MEMORY_SAVED, title = entry.title.as_str()).to_string(),
    )
}

pub(super) fn updated(call: &ToolCall, entry: &MemoryEntry) -> ToolResult {
    committed(
        call,
        entry.path.clone(),
        t!(MEMORY_UPDATED, title = entry.title.as_str()).to_string(),
    )
}

pub(super) fn forgotten(call: &ToolCall, path: &str) -> ToolResult {
    committed(
        call,
        path.to_owned(),
        t!(MEMORY_FORGOTTEN, path = path).to_string(),
    )
}

fn committed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    ToolResult {
        operation,
        bounded_output: Some(message),
        ..ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::Committed)
    }
}

pub(super) fn partial(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Failed,
        EffectOutcome::Partial,
        message,
    )
}

pub(super) fn rejected(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Rejected,
        EffectOutcome::None,
        message,
    )
}

pub(super) fn failed(call: &ToolCall, operation: String, message: String) -> ToolResult {
    base(
        call,
        operation,
        ExecutionOutcome::Failed,
        EffectOutcome::None,
        message,
    )
}

fn base(
    call: &ToolCall,
    operation: String,
    execution_outcome: ExecutionOutcome,
    effect_outcome: EffectOutcome,
    message: String,
) -> ToolResult {
    ToolResult {
        operation,
        bounded_output: Some(message),
        ..ToolResult::new(call, execution_outcome, effect_outcome)
    }
}

pub(super) fn match_list(query: &str, matches: &[SearchMatch], limit: Option<u64>) -> String {
    if matches.is_empty() {
        return t!(MEMORY_NO_MATCHES, query = query).to_string();
    }
    let shown = limit
        .and_then(|limit| usize::try_from(limit).ok())
        .map_or(matches.len(), |limit| limit.min(matches.len()));
    let more = matches.len() - shown;
    matches
        .iter()
        .take(shown)
        .map(|hit| {
            format!(
                "- [{}]({}) - {} - {} - {}",
                hit.title,
                hit.path,
                hit.entry_type.as_str(),
                hit.updated,
                hit.hook
            )
        })
        .chain((more > 0).then(|| t!(MEMORY_MORE_MATCHES, count = more).to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn search_result(call: &ToolCall, query: &str) -> ToolResult {
    ToolResult {
        operation: format!("search {query}"),
        ..ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::None)
    }
}

pub(super) struct MemoryReadBody<'a> {
    pub entry: &'a MemoryEntry,
    pub text: String,
    pub served: ServedFile,
    pub omission: Option<Omission>,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
}

pub(super) fn read_body(call: &ToolCall, spec: MemoryReadBody<'_>) -> ToolResult {
    let MemoryReadBody {
        entry,
        text,
        served,
        omission,
        output_file,
        output_unavailable,
    } = spec;
    ToolResult {
        operation: entry.path.clone(),
        bounded_output: (!text.is_empty()).then_some(text),
        omission,
        output_file,
        output_unavailable,
        served: Some(served),
        ..ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::None)
    }
}
