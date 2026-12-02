use super::{Block, SystemVisibility, ToolStatus};

pub fn transcript_markdown(session: &str, model: &str, blocks: &[Block]) -> String {
    let mut output = String::new();
    output.push_str("# lh transcript\n\n");
    output.push_str(&format!("- Session: `{session}`\n"));
    output.push_str(&format!("- Model: `{model}`\n\n"));
    for block in blocks {
        render_block(block, &mut output);
    }
    output
}

fn render_block(block: &Block, output: &mut String) {
    match block {
        Block::User { text } => {
            output.push_str("## User\n\n");
            let display = crate::skills::display_text(text);
            push_text(&display, output);
        }
        Block::Assistant { thinking, text } => {
            output.push_str("## Assistant\n\n");
            push_thinking(thinking.as_deref(), output);
            push_text(text, output);
        }
        Block::Streaming { thinking, text } => {
            output.push_str("## Assistant (in progress)\n\n");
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
            output.push_str(&format!(
                "## Tool `{tool_name}` — {}\n\n",
                status_label(*status)
            ));
            if *duration_ms > 0 {
                output.push_str(&format!("- Duration: {duration_ms} ms\n"));
            }
            if *masked {
                output.push_str("- Output was masked to bound context\n");
            }
            if let Some(path) = output_file {
                output.push_str(&format!("- Full output: `{path}`\n"));
            }
            output.push('\n');
            output.push_str("### Input\n\n");
            push_code_block(operation, "json", output);
            if let Some(text) = tool_output.as_ref().filter(|text| !text.trim().is_empty()) {
                output.push_str("\n### Output\n\n");
                push_code_block(text, "text", output);
            }
            output.push('\n');
        }
        Block::System { text, visibility } => {
            if *visibility == SystemVisibility::CompactionDivider {
                output.push_str("---\n\n");
                return;
            }
            output.push_str(&format!(
                "## System ({})\n\n",
                match visibility {
                    SystemVisibility::LocalNotSent => "local, not sent",
                    SystemVisibility::SentToModel => "sent to model",
                    SystemVisibility::CompactionDivider => "compaction boundary",
                }
            ));
            push_text(text, output);
        }
        Block::Plan { entries } => {
            output.push_str("## Plan\n\n");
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
    output.push_str("<details><summary>Thinking</summary>\n\n");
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

fn status_label(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "running",
        ToolStatus::Background => "background",
        ToolStatus::Completed => "completed",
        ToolStatus::Failed => "failed",
        ToolStatus::Rejected => "rejected",
        ToolStatus::Interrupted => "interrupted",
        ToolStatus::Unknown => "unknown",
    }
}
