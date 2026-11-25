use serde::Serialize;

use lh_core::UsageTotals;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecStatus {
    Completed,
    Failed,
    Invalid,
    ApprovalRequired,
    NeedsInput,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecErrorKind {
    ApprovalRequired,
    NeedsInput,
    Configuration,
    Provider,
    ToolFailure,
    Interruption,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypedExecError {
    pub kind: ExecErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PendingApproval {
    pub action_kind: String,
    pub resource: String,
    pub location: &'static str,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuestionOptionOutput {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PendingQuestion {
    pub question: String,
    pub options: Vec<QuestionOptionOutput>,
    pub allow_freeform: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UsageOutput {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UsageSummary {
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
        let kinds = [totals.turn, totals.side, totals.summary, totals.research];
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
pub struct BoundedChildOutput {
    pub child_id: String,
    pub agent: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounded_report: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BoundedTaskOutput {
    pub task_id: String,
    pub disposition: &'static str,
    pub state: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExecJsonResult {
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
    pub pending_question: Option<PendingQuestion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<TypedExecError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExecJsonlEvent {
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

pub fn redact_text(input: &str, secrets: &[String]) -> String {
    let mut cleaned = input.to_owned();
    for secret in secrets {
        if !secret.is_empty() && cleaned.contains(secret) {
            cleaned = cleaned.replace(secret, "<redacted>");
        }
    }
    cleaned
}

pub fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            } else if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\x07' {
                        break;
                    }
                    if next == '\x1b' && matches!(chars.peek(), Some('\\')) {
                        chars.next();
                        break;
                    }
                }
            }
            continue;
        }
        output.push(character);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_csi_and_osc_sequences() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m text"), "red text");
        assert_eq!(strip_ansi("\x1b]0;title\x07ok"), "ok");
    }

    #[test]
    fn redact_text_replaces_loaded_secrets() {
        let secrets = vec!["sk-secret-12345".to_owned()];
        assert_eq!(
            redact_text("header sk-secret-12345 failed", &secrets),
            "header <redacted> failed"
        );
    }
}
