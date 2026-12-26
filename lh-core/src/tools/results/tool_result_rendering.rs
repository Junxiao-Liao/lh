use rust_i18n::t;

use super::{
    strings::{
        CONTINUE_OFFSET, FOOTER, FULL_OUTPUT, HEADER, HEADER_STATUS, LINE_BEGINNING,
        OMISSION_BYTES, OMISSION_LINES, OUTPUT_UNAVAILABLE, PARTIAL_LINE, SERVED_RANGE,
    },
    tool_result::{ReachedLimit, ToolResult},
    tool_result_status::status_clauses,
};

const OPERATION_LIMIT: usize = 120;

pub(crate) fn render_tool_result(result: &ToolResult) -> String {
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
        if let Some(omission) = &result.omission
            && omission.first_line_partial
        {
            let line = served.first_line;
            sentences
                .push(t!(LINE_BEGINNING, line = line, bytes = omission.omitted_bytes).to_string());
        }
        if served.last_line < served.total_lines {
            sentences.push(t!(CONTINUE_OFFSET, offset = served.last_line + 1).to_string());
        }
    } else if let Some(omission) = &result.omission {
        sentences.push(match omission.reached_limit {
            ReachedLimit::Lines => t!(OMISSION_LINES, count = omission.omitted_lines).to_string(),
            ReachedLimit::Bytes => t!(OMISSION_BYTES, count = omission.omitted_bytes).to_string(),
        });
        if omission.first_line_partial {
            sentences.push(t!(PARTIAL_LINE).to_string());
        }
    }
    if result.output_unavailable {
        sentences.push(t!(OUTPUT_UNAVAILABLE).to_string());
    }
    if let Some(output_file) = result.file_with_more_output() {
        sentences.push(t!(FULL_OUTPUT, path = output_file.path.as_str()).to_string());
    }
    (!sentences.is_empty()).then(|| t!(FOOTER, sentences = sentences.join(" ")).to_string())
}
