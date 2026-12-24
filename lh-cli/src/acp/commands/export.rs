use std::path::PathBuf;

use lh_core::api::{
    agents::render_subtask_report,
    session::{EntryPayload, decode_entry},
};
use rust_i18n::t;

use super::SlashDisposition;
use crate::acp::{runtime::AcpSession, strings as acp_strings};

pub(super) async fn export_session_markdown(
    session: &AcpSession,
    raw_path: &str,
) -> SlashDisposition {
    let entries = match session.active_entries().await {
        Ok(entries) => entries,
        Err(error) => {
            return SlashDisposition::Failed {
                message: error.to_string(),
            };
        }
    };
    let target = if raw_path.is_empty() {
        lh_core::api::project_state::user_exports_directory(&session.workspace.home)
            .join(format!("lh-session-{}.md", session.id))
    } else {
        let candidate = PathBuf::from(raw_path);
        if candidate.is_absolute() {
            candidate
        } else {
            session.cwd.join(candidate)
        }
    };
    let mut markdown = format!(
        "{}\n\n",
        t!(acp_strings::EXPORT_TITLE, id = session.id.as_str())
    );
    let project = session.runner.project_state();
    for entry in &entries {
        match decode_entry(entry).with_output_files_resolved_in(&project) {
            EntryPayload::UserMessage(text) => {
                let display = crate::skills::display_text(&text);
                markdown.push_str(t!(acp_strings::EXPORT_USER_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&display);
                markdown.push_str("\n\n");
            }
            EntryPayload::AssistantMessage(text) => {
                markdown.push_str(t!(acp_strings::EXPORT_ASSISTANT_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&text);
                markdown.push_str("\n\n");
            }
            EntryPayload::PartialAssistant(partial) if !partial.text.trim().is_empty() => {
                markdown.push_str(t!(acp_strings::EXPORT_ASSISTANT_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&partial.text);
                markdown.push_str("\n\n[interrupted]\n\n");
            }
            EntryPayload::ToolCall(call) => {
                markdown.push_str(&format!(
                    "{}\n\n```json\n{}\n```\n\n",
                    t!(
                        acp_strings::EXPORT_TOOL_CALL_HEADING,
                        tool = call.tool_name.as_str()
                    ),
                    call.arguments
                ));
            }
            EntryPayload::ToolResult(result) => {
                let body = result.bounded_output.as_deref().unwrap_or("");
                markdown.push_str(&format!(
                    "{}\n\n{}\n\n",
                    t!(
                        acp_strings::EXPORT_TOOL_RESULT_HEADING,
                        tool = result.tool_name.as_str(),
                        status = format!("{:?}", result.execution_outcome)
                    ),
                    body
                ));
            }
            EntryPayload::SubtaskReport(report) => {
                markdown.push_str(&format!(
                    "{}\n\n{}\n\n",
                    t!(
                        acp_strings::EXPORT_SUBTASK_HEADING,
                        agent = report.agent.as_str()
                    ),
                    render_subtask_report(&report)
                ));
            }
            _ => {}
        }
    }
    let write_target = target.clone();
    match tokio::task::spawn_blocking(move || {
        lh_core::api::project_state::write_atomic(&write_target, markdown.as_bytes())
    })
    .await
    {
        Ok(Ok(())) => SlashDisposition::Handled {
            output: t!(acp_strings::EXPORTED, path = target.display().to_string()).to_string(),
        },
        Ok(Err(error)) => SlashDisposition::Failed {
            message: t!(acp_strings::EXPORT_FAILED, error = error.to_string()).to_string(),
        },
        Err(error) => SlashDisposition::Failed {
            message: t!(acp_strings::EXPORT_FAILED, error = error.to_string()).to_string(),
        },
    }
}
