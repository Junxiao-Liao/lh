use serde::{Deserialize, Serialize};

use super::secret_scrubbing::bound_diagnostic;

const MAX_DIAGNOSTIC_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheOutcome {
    Hit,
    Miss,
    Unavailable,
}

impl CacheOutcome {
    pub fn from_counts(has_usage: bool, cache_read_tokens: Option<u64>) -> Self {
        if !has_usage {
            Self::Unavailable
        } else if cache_read_tokens.unwrap_or(0) > 0 {
            Self::Hit
        } else {
            Self::Miss
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugEvent {
    pub timestamp_ms: i64,
    pub session_id: String,
    #[serde(flatten)]
    pub kind: DebugEventKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DebugEventKind {
    ToolDispatched {
        entry_ordinal: i64,
        call_id: String,
        tool_name: String,
    },
    ToolCompleted {
        entry_ordinal: i64,
        call_id: String,
        tool_name: String,
        location: String,
        outcome: String,
        effect_outcome: String,
        exit_code: Option<i32>,
        termination: Option<String>,
        output_file_id: Option<String>,
        duration_ms: u64,
    },
    ApprovalDecided {
        call_entry: i64,
        action_kind: String,
        resource: String,
        location: String,
        mode: String,
        verdict: String,
        outcome: String,
        grant_scope: Option<String>,
        reason: Option<String>,
    },
    ModeChanged {
        from: String,
        to: String,
        source: String,
    },
    ProviderRequested {
        purpose: String,
        model: String,
        #[serde(default)]
        protocol: Option<String>,
        #[serde(default)]
        thinking_level: Option<String>,
        duration_ms: u64,
        outcome: String,
        uncached_input_tokens: Option<u64>,
        cache_read_tokens: Option<u64>,
        cache_write_tokens: Option<u64>,
        output_tokens: Option<u64>,
        reasoning_tokens: Option<u64>,
        cache_outcome: CacheOutcome,
        error_kind: Option<String>,
    },
    SandboxLifecycle {
        phase: String,
        cpus: Option<u8>,
        memory_mb: Option<u32>,
        disk_mb: Option<u32>,
        open_network: Option<bool>,
        detail: Option<String>,
    },
    ChildLifecycle {
        child_id: String,
        agent: String,
        disposition: String,
        phase: String,
        model: Option<String>,
        external: bool,
    },
    TaskLifecycle {
        task_id: String,
        disposition: String,
        phase: String,
        exit_code: Option<i32>,
        location: Option<String>,
    },
    Error {
        operation: String,
        context: Option<String>,
        message: String,
    },
}

impl DebugEventKind {
    pub fn sanitized(self) -> Self {
        match self {
            Self::ApprovalDecided {
                call_entry,
                action_kind,
                resource,
                location,
                mode,
                verdict,
                outcome,
                grant_scope,
                reason,
            } => Self::ApprovalDecided {
                call_entry,
                action_kind,
                resource: bound_diagnostic(&resource, MAX_DIAGNOSTIC_CHARS),
                location,
                mode,
                verdict,
                outcome,
                grant_scope,
                reason: reason.map(|text| bound_diagnostic(&text, MAX_DIAGNOSTIC_CHARS)),
            },
            Self::SandboxLifecycle {
                phase,
                cpus,
                memory_mb,
                disk_mb,
                open_network,
                detail,
            } => Self::SandboxLifecycle {
                phase,
                cpus,
                memory_mb,
                disk_mb,
                open_network,
                detail: detail.map(|text| bound_diagnostic(&text, MAX_DIAGNOSTIC_CHARS)),
            },
            Self::Error {
                operation,
                context,
                message,
            } => Self::Error {
                operation,
                context: context.map(|text| bound_diagnostic(&text, MAX_DIAGNOSTIC_CHARS)),
                message: bound_diagnostic(&message, MAX_DIAGNOSTIC_CHARS),
            },
            other => other,
        }
    }
}

pub fn encode_event_line(event: &DebugEvent) -> Option<String> {
    let mut line = serde_json::to_string(event).ok()?;
    line.push('\n');
    Some(line)
}
