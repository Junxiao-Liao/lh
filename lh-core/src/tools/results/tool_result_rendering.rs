#[cfg(test)]
use crate::tools::ExecutionLocation;

use rust_i18n::t;

use super::{
    strings::{
        CONTINUE_OFFSET, FOOTER, FULL_OUTPUT, HEADER, HEADER_STATUS, OMISSION_BYTES,
        OMISSION_LINES, OUTPUT_UNAVAILABLE, PARTIAL_LINE, SERVED_RANGE,
    },
    tool_result::{ReachedLimit, ToolResult},
    tool_result_status::status_clauses,
};

const OPERATION_LIMIT: usize = 120;

pub fn render_tool_result(result: &ToolResult) -> String {
    let mut text = header(result);
    if let Some(output) = &result.bounded_output {
        text.push_str("\n\n");
        text.push_str(output);
    }
    if let Some(footer) = footer(result) {
        text.push_str("\n\n");
        text.push_str(&footer);
    }
    text
}

fn header(result: &ToolResult) -> String {
    let operation = truncated_operation(&result.operation);
    let clauses = status_clauses(result);
    if clauses.is_empty() {
        t!(HEADER, operation = operation.as_str()).to_string()
    } else {
        t!(
            HEADER_STATUS,
            operation = operation.as_str(),
            status = clauses.join("; ")
        )
        .to_string()
    }
}

fn truncated_operation(operation: &str) -> String {
    let mut chars = operation.chars();
    let head: String = chars.by_ref().take(OPERATION_LIMIT).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

fn footer(result: &ToolResult) -> Option<String> {
    let mut sentences = Vec::new();
    if let Some(served) = &result.served {
        sentences.push(
            t!(
                SERVED_RANGE,
                first = served.first_line,
                last = served.last_line,
                total = served.total_lines
            )
            .to_string(),
        );
        if served.last_line < served.total_lines {
            sentences.push(t!(CONTINUE_OFFSET, offset = served.last_line + 1).to_string());
        }
    } else if let Some(omission) = &result.omission {
        sentences.push(match omission.reached_limit {
            ReachedLimit::Lines => t!(OMISSION_LINES, count = omission.omitted_lines).to_string(),
            ReachedLimit::Bytes => t!(OMISSION_BYTES, count = omission.omitted_bytes).to_string(),
        });
    }
    if let Some(omission) = &result.omission
        && omission.first_line_partial
    {
        sentences.push(t!(PARTIAL_LINE).to_string());
    }
    if result.output_unavailable {
        sentences.push(t!(OUTPUT_UNAVAILABLE).to_string());
    }
    if let Some(output_file) = &result.output_file {
        sentences.push(t!(FULL_OUTPUT, path = output_file.path.as_str()).to_string());
    }
    (!sentences.is_empty()).then(|| t!(FOOTER, sentences = sentences.join(" ")).to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::results::{
        EffectOutcome, ExecutionOutcome, Omission, OutputFileId, OutputFileReference, Termination,
    };

    fn result(
        execution_outcome: ExecutionOutcome,
        effect_outcome: EffectOutcome,
        bounded_output: Option<&str>,
        omission: Option<Omission>,
        output_file: Option<OutputFileReference>,
    ) -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            operation: "cargo test".into(),
            execution_outcome,
            effect_outcome,
            termination: None,
            exit_code: None,
            bounded_output: bounded_output.map(str::to_owned),
            omission,
            output_file,
            output_unavailable: false,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        }
    }

    fn output_file() -> OutputFileReference {
        OutputFileReference {
            output_file_id: OutputFileId::new("out-1").unwrap(),
            path: ".agents/sessions/s1/out-1.log".into(),
        }
    }

    #[test]
    fn the_header_states_the_operation_and_its_status_without_the_tool_name() {
        let mut completed = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            Some("test result: ok"),
            None,
            None,
        );
        completed.exit_code = Some(0);
        assert_eq!(
            render_tool_result(&completed),
            "cargo test: exit 0\n\ntest result: ok"
        );
    }

    #[test]
    fn a_result_without_a_status_clause_is_the_operation_alone() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Completed,
            EffectOutcome::None,
            None,
            None,
            None,
        ));
        assert_eq!(text, "cargo test");
        let uncertain = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            None,
            None,
            None,
        );
        assert_eq!(render_tool_result(&uncertain), "cargo test");
    }

    #[test]
    fn an_effect_clause_follows_the_outcome_clause() {
        let mut failed = result(
            ExecutionOutcome::Failed,
            EffectOutcome::Possible,
            None,
            None,
            None,
        );
        failed.exit_code = Some(1);
        assert_eq!(
            render_tool_result(&failed),
            "cargo test: exit 1; changes may have applied"
        );
        let committed = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Committed,
            None,
            None,
            None,
        );
        assert_eq!(
            render_tool_result(&committed),
            "cargo test: changes applied"
        );
        let partial = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Partial,
            None,
            None,
            None,
        );
        assert_eq!(
            render_tool_result(&partial),
            "cargo test: changes partially applied"
        );
    }

    #[test]
    fn termination_leads_the_status_clause() {
        let mut timed_out = result(
            ExecutionOutcome::Failed,
            EffectOutcome::Possible,
            None,
            None,
            None,
        );
        timed_out.termination = Some(Termination::TimedOut { seconds: 5 });
        assert_eq!(
            render_tool_result(&timed_out),
            "cargo test: timed out after 5s; changes may have applied"
        );
        let mut interrupted = result(
            ExecutionOutcome::Rejected,
            EffectOutcome::None,
            None,
            None,
            None,
        );
        interrupted.termination = Some(Termination::Interrupted);
        assert_eq!(render_tool_result(&interrupted), "cargo test: interrupted");
    }

    #[test]
    fn a_signal_kill_names_the_signal() {
        let mut signaled = result(
            ExecutionOutcome::Unknown,
            EffectOutcome::Possible,
            None,
            None,
            None,
        );
        signaled.termination = Some(Termination::Signaled { signal: 9 });
        assert_eq!(
            render_tool_result(&signaled),
            "cargo test: killed by signal 9; changes may have applied"
        );
    }

    #[test]
    fn an_unobserved_outcome_says_so() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Unknown,
            EffectOutcome::Possible,
            None,
            None,
            None,
        ));
        assert_eq!(
            text,
            "cargo test: outcome not observed; changes may have applied"
        );
    }

    #[test]
    fn a_rejected_call_states_it_without_an_effect_clause() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Rejected,
            EffectOutcome::None,
            Some("command must be a non-empty string"),
            None,
            None,
        ));
        assert_eq!(
            text,
            "cargo test: rejected\n\ncommand must be a non-empty string"
        );
    }

    #[test]
    fn omission_and_output_file_render_as_one_bracketed_footer() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Completed,
            EffectOutcome::Committed,
            Some("test result: ok"),
            Some(Omission {
                reached_limit: ReachedLimit::Lines,
                omitted_lines: 12,
                omitted_bytes: 3400,
                first_line_partial: false,
            }),
            Some(output_file()),
        ));
        assert_eq!(
            text,
            "cargo test: changes applied\n\ntest result: ok\n\n\
             [12 lines omitted at the line limit. Full output: .agents/sessions/s1/out-1.log]"
        );
    }

    #[test]
    fn byte_limit_names_bytes() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Failed,
            EffectOutcome::Possible,
            Some("error:"),
            Some(Omission {
                reached_limit: ReachedLimit::Bytes,
                omitted_lines: 40,
                omitted_bytes: 3400,
                first_line_partial: false,
            }),
            None,
        ));
        assert!(text.ends_with("[3400 bytes omitted at the byte limit.]"));
    }

    #[test]
    fn a_partial_first_line_is_stated_explicitly() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            None,
            Some(Omission {
                reached_limit: ReachedLimit::Bytes,
                omitted_lines: 1,
                omitted_bytes: 300,
                first_line_partial: true,
            }),
            Some(output_file()),
        ));
        assert!(text.contains(
            "[300 bytes omitted at the byte limit. The first line shown is only the tail of a longer line. Full output: .agents/sessions/s1/out-1.log]"
        ));
    }

    #[test]
    fn output_file_without_omission_renders_the_file_alone() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Completed,
            EffectOutcome::Committed,
            None,
            None,
            Some(output_file()),
        ));
        assert_eq!(
            text,
            "cargo test: changes applied\n\n[Full output: .agents/sessions/s1/out-1.log]"
        );
    }

    #[test]
    fn an_unsaved_output_file_is_stated_in_the_footer() {
        let mut unsaved = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            Some("tail"),
            None,
            None,
        );
        unsaved.output_unavailable = true;
        assert_eq!(
            render_tool_result(&unsaved),
            "cargo test\n\ntail\n\n\
             [Full output was not saved; only the bounded tail is available.]"
        );
    }

    #[test]
    fn a_long_operation_is_truncated_in_the_header() {
        let mut long = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Unknown,
            None,
            None,
            None,
        );
        long.operation = "x".repeat(200);
        long.exit_code = Some(0);
        assert_eq!(
            render_tool_result(&long),
            format!("{}...: exit 0", "x".repeat(OPERATION_LIMIT))
        );
    }
}
