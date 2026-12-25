use rust_i18n::t;

use crate::{
    project_memory::{MemoryEntry, SearchMatch},
    provider::ToolCall,
    tools::results::{
        EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ServedFile, ToolResult,
        bound_head,
    },
};

use super::strings::{MEMORY_FORGOTTEN, MEMORY_NO_MATCHES, MEMORY_SAVED, MEMORY_UPDATED};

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

pub(super) fn search_results(call: &ToolCall, query: &str, matches: &[SearchMatch]) -> ToolResult {
    let text = if matches.is_empty() {
        t!(MEMORY_NO_MATCHES, query = query).to_string()
    } else {
        matches
            .iter()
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
            .collect::<Vec<_>>()
            .join("\n")
    };
    let bounded = bound_head(&text, &crate::tools::results::DEFAULT_OUTPUT_LIMITS);
    ToolResult {
        operation: format!("search {query}"),
        bounded_output: bounded.text,
        omission: bounded.omission,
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
