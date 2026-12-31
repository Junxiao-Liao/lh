use serde::Serialize;

use lh_core::api::session::UsageTotals;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ExecStatus {
    Completed,
    Failed,
    Invalid,
    ApprovalRequired,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ExecErrorKind {
    ApprovalRequired,
    Configuration,
    Provider,
    ToolFailure,
    Interruption,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct TypedExecError {
    pub kind: ExecErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PendingApproval {
    pub action_kind: String,
    pub resource: String,
    pub location: &'static str,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct UsageOutput {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct UsageSummary {
    pub reported_tokens: u64,
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
}

impl From<UsageTotals> for UsageSummary {
    fn from(totals: UsageTotals) -> Self {
        let kinds = [
            totals.turn,
            totals.side,
            totals.summary,
            totals.child,
            totals.deep_research,
        ];
        let reasoning = kinds
            .iter()
            .filter_map(|kind| kind.reasoning)
            .reduce(|acc, value| acc + value);
        Self {
            reported_tokens: kinds.iter().map(|kind| kind.reported).sum(),
            uncached_input: kinds.iter().map(|kind| kind.uncached_input).sum(),
            cache_read: kinds.iter().map(|kind| kind.cache_read).sum(),
            cache_write: kinds.iter().map(|kind| kind.cache_write).sum(),
            output: kinds.iter().map(|kind| kind.output).sum(),
            reasoning,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct BoundedChildOutput {
    pub child_id: String,
    pub agent: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounded_report: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct BoundedTaskOutput {
    pub task_id: String,
    pub disposition: &'static str,
    pub state: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct ExecJsonResult {
    pub session_id: String,
    pub status: ExecStatus,
    pub final_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub allow_mutations: bool,
    pub execution_location: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageSummary>,
    pub children: Vec<BoundedChildOutput>,
    pub tasks: Vec<BoundedTaskOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_approval: Option<PendingApproval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<TypedExecError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum ExecJsonlEvent {
    Start {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        allow_mutations: bool,
        execution_location: &'static str,
    },
    Turn {
        phase: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        ordinal: Option<i64>,
    },
    Tool {
        phase: &'static str,
        call_id: String,
        tool_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        operation: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        outcome: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        execution_location: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        bounded_output: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_file: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    Task {
        task_id: String,
        disposition: &'static str,
        state: String,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    Child {
        child_id: String,
        agent: String,
        disposition: &'static str,
        state: String,
        model: String,
    },
    DynamicWorkflow {
        run_id: String,
        name: String,
        state: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
        spent_tokens: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        budget_tokens: Option<u64>,
    },
    DynamicWorkflowAgent {
        run_id: String,
        start_order: i64,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
        agent: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        child_id: Option<String>,
        state: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        tokens: Option<u64>,
    },
    RequestPaused {
        reason: String,
        delay_ms: u64,
    },
    Usage {
        kind: &'static str,
        duration_ms: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<UsageOutput>,
    },
    Error {
        kind: ExecErrorKind,
        message: String,
    },
    Result {
        #[serde(flatten)]
        result: Box<ExecJsonResult>,
    },
}

pub(super) fn redact_text(input: &str, secrets: &[String]) -> String {
    let mut cleaned = input.to_owned();
    for secret in secrets {
        if !secret.is_empty() && cleaned.contains(secret) {
            cleaned = cleaned.replace(secret, "<redacted>");
        }
    }
    cleaned
}

pub(super) fn strip_ansi(input: &str) -> String {
    strip_ansi_escapes::strip_str(input)
}
