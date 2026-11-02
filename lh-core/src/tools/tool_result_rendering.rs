use rust_i18n::t;

use super::{
    strings::{
        EFFECT_COMMITTED, EFFECT_NONE, EFFECT_PARTIAL, EFFECT_POSSIBLE, EFFECT_UNKNOWN,
        EXECUTION_COMPLETED, EXECUTION_FAILED, EXECUTION_REJECTED, EXECUTION_RUNNING,
        EXECUTION_UNKNOWN, EXIT_SUFFIX, FOOTER, FULL_OUTPUT, HEADER, OMISSION_BYTES,
        OMISSION_LINES,
    },
    tool_result::{EffectOutcome, ExecutionOutcome, ReachedLimit, ToolResult},
};

pub fn render_tool_result(result: &ToolResult) -> String {
    let mut text = t!(
        HEADER,
        tool_name = result.tool_name.as_str(),
        operation = result.operation.as_str(),
        execution_outcome = t!(execution_key(result.execution_outcome)),
        effect_outcome = t!(effect_key(result.effect_outcome)),
    )
    .to_string();
    if let Some(exit_code) = result.exit_code {
        text.push_str(&t!(EXIT_SUFFIX, exit_code = exit_code));
    }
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

fn execution_key(outcome: ExecutionOutcome) -> &'static str {
    match outcome {
        ExecutionOutcome::Completed => EXECUTION_COMPLETED,
        ExecutionOutcome::Running => EXECUTION_RUNNING,
        ExecutionOutcome::Rejected => EXECUTION_REJECTED,
        ExecutionOutcome::Failed => EXECUTION_FAILED,
        ExecutionOutcome::Unknown => EXECUTION_UNKNOWN,
    }
}

fn effect_key(outcome: EffectOutcome) -> &'static str {
    match outcome {
        EffectOutcome::None => EFFECT_NONE,
        EffectOutcome::Committed => EFFECT_COMMITTED,
        EffectOutcome::Partial => EFFECT_PARTIAL,
        EffectOutcome::Possible => EFFECT_POSSIBLE,
        EffectOutcome::Unknown => EFFECT_UNKNOWN,
    }
}

fn footer(result: &ToolResult) -> Option<String> {
    let mut sentences = Vec::new();
    if let Some(omission) = &result.omission {
        sentences.push(match omission.reached_limit {
            ReachedLimit::Lines => t!(OMISSION_LINES, count = omission.omitted_lines).to_string(),
            ReachedLimit::Bytes => t!(OMISSION_BYTES, count = omission.omitted_bytes).to_string(),
        });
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
    use crate::{
        session_store::OutputFileId,
        tools::{Omission, OutputFileReference, ReachedLimit},
    };

    fn result(
        execution_outcome: ExecutionOutcome,
        effect_outcome: EffectOutcome,
        bounded_output: Option<&str>,
        omission: Option<Omission>,
        output_file: Option<OutputFileReference>,
    ) -> ToolResult {
        ToolResult {
            tool_name: "bash".into(),
            operation: "cargo test".into(),
            execution_outcome,
            effect_outcome,
            exit_code: None,
            bounded_output: bounded_output.map(str::to_owned),
            omission,
            output_file,
        }
    }

    fn output_file() -> OutputFileReference {
        OutputFileReference {
            output_file_id: OutputFileId::new("out-1").unwrap(),
            path: ".agents/sessions/s1/out-1.log".into(),
        }
    }

    #[test]
    fn header_always_states_execution_and_effect() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Completed,
            EffectOutcome::None,
            Some("test result: ok"),
            None,
            None,
        ));
        assert_eq!(
            text,
            "bash cargo test: completed, no changes\n\ntest result: ok"
        );
    }

    #[test]
    fn exit_code_appends_to_the_header_when_present() {
        let mut with_exit = result(
            ExecutionOutcome::Completed,
            EffectOutcome::Committed,
            Some("test result: FAILED"),
            None,
            None,
        );
        with_exit.exit_code = Some(1);
        assert_eq!(
            render_tool_result(&with_exit),
            "bash cargo test: completed, changes applied, exit 1\n\ntest result: FAILED"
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
            }),
            Some(output_file()),
        ));
        assert_eq!(
            text,
            "bash cargo test: completed, changes applied\n\ntest result: ok\n\n\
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
            }),
            None,
        ));
        assert!(text.ends_with("[3400 bytes omitted at the byte limit.]"));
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
            "bash cargo test: completed, changes applied\n\n[Full output: .agents/sessions/s1/out-1.log]"
        );
    }

    #[test]
    fn uncertain_effect_states_it_without_a_footer() {
        let text = render_tool_result(&result(
            ExecutionOutcome::Failed,
            EffectOutcome::Unknown,
            None,
            None,
            None,
        ));
        assert_eq!(text, "bash cargo test: failed, changes unknown");
    }
}
