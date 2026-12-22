use rust_i18n::t;

use super::{
    Block, SystemVisibility, ToolStatus,
    strings::{
        EXPORT_ASSISTANT_HEADING, EXPORT_ASSISTANT_PROGRESS_HEADING, EXPORT_DURATION_LINE,
        EXPORT_FULL_OUTPUT_LINE, EXPORT_INPUT_HEADING, EXPORT_MASKED_NOTE, EXPORT_MODEL_LINE,
        EXPORT_OUTPUT_HEADING, EXPORT_PLAN_HEADING, EXPORT_SESSION_LINE, EXPORT_SYSTEM_HEADING,
        EXPORT_THINKING_SUMMARY, EXPORT_TITLE, EXPORT_TOOL_HEADING, EXPORT_USER_HEADING,
        EXPORT_VISIBILITY_COMPACTION, EXPORT_VISIBILITY_LOCAL, EXPORT_VISIBILITY_SENT,
    },
};

pub fn transcript_markdown(session: &str, model: &str, blocks: &[Block]) -> String {
    let mut output = String::new();
    output.push_str(t!(EXPORT_TITLE).as_ref());
    output.push_str("\n\n");
    output.push_str(t!(EXPORT_SESSION_LINE, session = session).as_ref());
    output.push('\n');
    output.push_str(t!(EXPORT_MODEL_LINE, model = model).as_ref());
    output.push_str("\n\n");
    for block in blocks {
        render_block(block, &mut output);
    }
    output
}

fn render_block(block: &Block, output: &mut String) {
    match block {
        Block::User { text } => {
            output.push_str(t!(EXPORT_USER_HEADING).as_ref());
            output.push_str("\n\n");
            let display = crate::skills::display_text(text);
            push_text(&display, output);
        }
        Block::Assistant { thinking, text } => {
            output.push_str(t!(EXPORT_ASSISTANT_HEADING).as_ref());
            output.push_str("\n\n");
            push_thinking(thinking.as_deref(), output);
            push_text(text, output);
        }
        Block::Streaming { thinking, text } => {
            output.push_str(t!(EXPORT_ASSISTANT_PROGRESS_HEADING).as_ref());
            output.push_str("\n\n");
            push_thinking(
                Some(thinking.as_str()).filter(|text| !text.trim().is_empty()),
                output,
            );
            push_text(text, output);
        }
        Block::Tool {
            tool_name,
            operation,
            status,
            duration_ms,
            output: tool_output,
            output_file,
            masked,
            ..
        } => {
            output.push_str(
                t!(
                    EXPORT_TOOL_HEADING,
                    tool = tool_name,
                    status = status_label(*status)
                )
                .as_ref(),
            );
            output.push_str("\n\n");
            if *duration_ms > 0 {
                output.push_str(t!(EXPORT_DURATION_LINE, ms = duration_ms.to_string()).as_ref());
                output.push('\n');
            }
            if *masked {
                output.push_str(t!(EXPORT_MASKED_NOTE).as_ref());
                output.push('\n');
            }
            if let Some(path) = output_file {
                output.push_str(t!(EXPORT_FULL_OUTPUT_LINE, path = path).as_ref());
                output.push('\n');
            }
            output.push('\n');
            output.push_str(t!(EXPORT_INPUT_HEADING).as_ref());
            output.push_str("\n\n");
            push_code_block(operation, "json", output);
            if let Some(text) = tool_output.as_ref().filter(|text| !text.trim().is_empty()) {
                output.push('\n');
                output.push_str(t!(EXPORT_OUTPUT_HEADING).as_ref());
                output.push_str("\n\n");
                push_code_block(text, "text", output);
            }
            output.push('\n');
        }
        Block::System { text, visibility } => {
            if *visibility == SystemVisibility::CompactionDivider {
                output.push_str("---\n\n");
                return;
            }
            output.push_str(
                t!(
                    EXPORT_SYSTEM_HEADING,
                    visibility = visibility_label(*visibility)
                )
                .as_ref(),
            );
            output.push_str("\n\n");
            push_text(text, output);
        }
        Block::Plan { entries } => {
            output.push_str(t!(EXPORT_PLAN_HEADING).as_ref());
            output.push_str("\n\n");
            for (index, entry) in entries.iter().enumerate() {
                output.push_str(&format!(
                    "{}. [{}] {}\n",
                    index + 1,
                    entry.status.as_str(),
                    entry.content
                ));
            }
            output.push('\n');
        }
    }
}

fn push_text(text: &str, output: &mut String) {
    output.push_str(text);
    if !text.ends_with('\n') {
        output.push('\n');
    }
    output.push('\n');
}

fn push_thinking(thinking: Option<&str>, output: &mut String) {
    let Some(thinking) = thinking.filter(|text| !text.trim().is_empty()) else {
        return;
    };
    output.push_str("<details><summary>");
    output.push_str(t!(EXPORT_THINKING_SUMMARY).as_ref());
    output.push_str("</summary>\n\n");
    push_code_block(thinking, "text", output);
    output.push_str("\n</details>\n\n");
}

fn push_code_block(text: &str, language: &str, output: &mut String) {
    let longest = text
        .lines()
        .map(|line| {
            let mut longest = 0usize;
            let mut current = 0usize;
            for ch in line.chars() {
                if ch == '`' {
                    current += 1;
                    longest = longest.max(current);
                } else {
                    current = 0;
                }
            }
            longest
        })
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    output.push_str(&fence);
    output.push_str(language);
    output.push('\n');
    output.push_str(text);
    if !text.ends_with('\n') {
        output.push('\n');
    }
    output.push_str(&fence);
    output.push('\n');
}

fn visibility_label(visibility: SystemVisibility) -> String {
    match visibility {
        SystemVisibility::LocalNotSent => t!(EXPORT_VISIBILITY_LOCAL).to_string(),
        SystemVisibility::SentToModel => t!(EXPORT_VISIBILITY_SENT).to_string(),
        SystemVisibility::CompactionDivider => t!(EXPORT_VISIBILITY_COMPACTION).to_string(),
    }
}

fn status_label(status: ToolStatus) -> String {
    match status {
        ToolStatus::Running => t!(super::strings::RUNNING).to_string(),
        ToolStatus::Background => t!(super::strings::BACKGROUND).to_string(),
        ToolStatus::Completed => t!(super::strings::EXPORT_STATUS_COMPLETED).to_string(),
        ToolStatus::Failed => t!(super::strings::EXPORT_STATUS_FAILED).to_string(),
        ToolStatus::Rejected => t!(super::strings::EXPORT_STATUS_REJECTED).to_string(),
        ToolStatus::Interrupted => t!(super::strings::EXPORT_STATUS_INTERRUPTED).to_string(),
        ToolStatus::Unknown => t!(super::strings::EXPORT_STATUS_UNKNOWN).to_string(),
    }
}
