use std::num::NonZeroU16;

use lh_core::api::{
    deep_research::{DeepResearchDepth, DeepResearchLaunch},
    session::{CompactionOutcome, EntryOrdinal, EntryPayload, SubtaskOutcome, SubtaskRequest, decode_entry},
    storage::TimestampMs,
};
use rust_i18n::t;

use super::{SlashDisposition, available_commands, export::export_session_markdown, usage_failure};
use crate::{
    acp::{runtime::AcpSession, strings as acp_strings},
    engine::now_ms,
};

pub(super) async fn execute_command(
    name: &str,
    arguments: &str,
    session: &AcpSession,
    now: TimestampMs,
) -> SlashDisposition {
    let trimmed = arguments.trim();
    match name {
        "session" => cmd_session(session).await,
        "plan" => cmd_plan(session).await,
        "context" => cmd_context(session).await,
        "compact" => cmd_compact(session, trimmed).await,
        "btw" => cmd_btw(session, name, trimmed).await,
        "tree" => cmd_tree(session, name, trimmed, now).await,
        "deep-research" => cmd_deep_research(session, name, trimmed, now).await,
        "subtask" => cmd_subtask(session, name, trimmed, now).await,
        "reload" => match session.reload_workspace().await {
            Ok(summary) => SlashDisposition::Handled { output: summary },
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "skills" => cmd_skills(session).await,
        "config" => SlashDisposition::Handled {
            output: session.config_summary().await,
        },
        "export" => export_session_markdown(session, trimmed).await,
        "help" => {
            let catalog = session.skill_catalog().await;
            let lines: Vec<String> = available_commands(&catalog)
                .into_iter()
                .map(|command| format!("/{} - {}", command.name, command.description))
                .collect();
            SlashDisposition::Handled {
                output: lines.join("\n"),
            }
        }
        "model" => SlashDisposition::Failed {
            message: t!(acp_strings::USE_MODEL_SELECTOR).to_string(),
        },
        "effort" | "thinking" => SlashDisposition::Failed {
            message: t!(acp_strings::USE_EFFORT_SELECTOR).to_string(),
        },
        "login" | "connect" => SlashDisposition::Failed {
            message: t!(acp_strings::USE_TERMINAL_LOGIN).to_string(),
        },
        "logout" => SlashDisposition::Failed {
            message: t!(acp_strings::USE_LOGOUT).to_string(),
        },
        "new" | "resume" => SlashDisposition::Failed {
            message: t!(acp_strings::USE_CLIENT_SESSION_CONTROLS).to_string(),
        },
        other => SlashDisposition::Failed {
            message: t!(acp_strings::TUI_ONLY, name = other).to_string(),
        },
    }
}

async fn cmd_session(session: &AcpSession) -> SlashDisposition {
    match session.runner.metadata().await {
        Ok(meta) => SlashDisposition::Handled {
            output: t!(
                acp_strings::SESSION_INFO,
                id = meta.id.as_str(),
                title = meta
                    .title
                    .as_deref()
                    .unwrap_or(t!(acp_strings::UNTITLED).as_ref()),
                model = meta
                    .model
                    .as_deref()
                    .unwrap_or(t!(acp_strings::DEFAULT_MODEL).as_ref())
            )
            .to_string(),
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_plan(session: &AcpSession) -> SlashDisposition {
    match session.runner.plan().await {
        Ok(entries) if entries.is_empty() => SlashDisposition::Handled {
            output: t!(acp_strings::PLAN_EMPTY).to_string(),
        },
        Ok(entries) => {
            let lines: Vec<String> = entries
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    format!(
                        "{}. [{}] {}",
                        index + 1,
                        entry.status.as_str(),
                        entry.content
                    )
                })
                .collect();
            SlashDisposition::Handled {
                output: lines.join("\n"),
            }
        }
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_context(session: &AcpSession) -> SlashDisposition {
    match session.runner.context_report().await {
        Ok(report) => SlashDisposition::Handled {
            output: t!(
                acp_strings::CONTEXT_INFO,
                sections = report.sections.len().to_string(),
                tokens = report.total_estimated.to_string(),
                window = report
                    .window
                    .map(|w| w.to_string())
                    .unwrap_or_else(|| t!(acp_strings::UNKNOWN).to_string())
            )
            .to_string(),
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_compact(session: &AcpSession, trimmed: &str) -> SlashDisposition {
    let instructions = (!trimmed.is_empty()).then(|| trimmed.to_owned());
    let mut clock = now_ms;
    match session
        .runner
        .request_compaction(instructions, &mut clock)
        .await
    {
        Ok(outcome) => SlashDisposition::Handled {
            output: format_compaction_outcome(outcome),
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_btw(session: &AcpSession, name: &str, trimmed: &str) -> SlashDisposition {
    if trimmed.is_empty() {
        return usage_failure(name);
    }
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let cancel = tokio_util::sync::CancellationToken::new();
    let mut clock = now_ms;
    match session
        .runner
        .side_request(trimmed, tx, cancel, &mut clock)
        .await
    {
        Ok(answer) => SlashDisposition::Handled {
            output: answer.text.unwrap_or_default(),
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_tree(
    session: &AcpSession,
    name: &str,
    trimmed: &str,
    now: TimestampMs,
) -> SlashDisposition {
    if trimmed.is_empty() {
        let limit = NonZeroU16::new(200).unwrap_or(NonZeroU16::MIN);
        return match session.runner.history_page(None, limit).await {
            Ok(entries) => {
                let lines: Vec<String> = entries
                    .iter()
                    .filter_map(|entry| match decode_entry(entry) {
                        EntryPayload::UserMessage(text) | EntryPayload::AssistantMessage(text) => {
                            let preview: String = text.chars().take(60).collect();
                            Some(format!("#{} {preview}", entry.ordinal.0))
                        }
                        EntryPayload::PartialAssistant(partial)
                            if !partial.text.trim().is_empty() =>
                        {
                            let preview: String = partial.text.chars().take(60).collect();
                            Some(format!("#{} {preview} [interrupted]", entry.ordinal.0))
                        }
                        _ => None,
                    })
                    .collect();
                SlashDisposition::Handled {
                    output: if lines.is_empty() {
                        t!(acp_strings::TREE_EMPTY).to_string()
                    } else {
                        lines.join("\n")
                    },
                }
            }
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        };
    }
    let Ok(ordinal) = trimmed.trim_start_matches('#').parse::<i64>() else {
        return usage_failure(name);
    };
    match session
        .runner
        .set_active_leaf(Some(EntryOrdinal(ordinal)), now)
        .await
    {
        Ok(()) => SlashDisposition::Handled {
            output: t!(
                acp_strings::TREE_LEAF_MOVED,
                ordinal = ordinal.to_string()
            )
            .to_string(),
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_deep_research(
    session: &AcpSession,
    name: &str,
    trimmed: &str,
    now: TimestampMs,
) -> SlashDisposition {
    if trimmed.is_empty() {
        return usage_failure(name);
    }
    let (depth, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((head, tail)) => match DeepResearchDepth::parse(head.trim()) {
            Some(depth) => (depth, tail.trim()),
            None => (DeepResearchDepth::Standard, trimmed),
        },
        None => (DeepResearchDepth::Standard, trimmed),
    };
    if rest.is_empty() {
        return usage_failure(name);
    }
    let launch = DeepResearchLaunch {
        resume: None,
        question: Some(rest.to_owned()),
        depth: Some(depth),
        context_brief: None,
        parent_session_id: None,
        parallel: None,
        token_budget: None,
        search_tools: None,
        fetch_tools: None,
    };
    match session.runner.run_deep_research(launch, now).await {
        Ok(outcome) => SlashDisposition::Handled {
            output: outcome.report_markdown,
        },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_subtask(
    session: &AcpSession,
    name: &str,
    trimmed: &str,
    now: TimestampMs,
) -> SlashDisposition {
    let Some((agent, brief)) = trimmed.split_once(char::is_whitespace) else {
        return usage_failure(name);
    };
    let brief = brief.trim();
    if brief.is_empty() {
        return usage_failure(name);
    }
    let request = SubtaskRequest {
        agent: agent.trim().to_owned(),
        task: brief.to_owned(),
        label: None,
        model: None,
    };
    match session.runner.request_subtask(request, now).await {
        Ok(SubtaskOutcome::Pending) => SlashDisposition::Handled {
            output: t!(acp_strings::SUBTASK_PARKED).to_string(),
        },
        Ok(SubtaskOutcome::Recorded(report)) => SlashDisposition::Handled {
            output: t!(
                acp_strings::SUBTASK_COMPLETED,
                agent = report.agent.as_str(),
                report = report.report.as_str()
            )
            .to_string(),
        },
        Ok(SubtaskOutcome::Detached(child)) => SlashDisposition::Handled {
            output: t!(
                acp_strings::SUBTASK_DETACHED,
                child = child.child_id.as_str()
            )
            .to_string(),
        },
        Ok(SubtaskOutcome::Refused(reason)) => SlashDisposition::Failed { message: reason },
        Err(error) => SlashDisposition::Failed {
            message: error.to_string(),
        },
    }
}

async fn cmd_skills(session: &AcpSession) -> SlashDisposition {
    let catalog = session.skill_catalog().await;
    if catalog.summaries.is_empty() {
        SlashDisposition::Handled {
            output: t!(acp_strings::NO_SKILLS).to_string(),
        }
    } else {
        let lines: Vec<String> = catalog
            .summaries
            .iter()
            .map(|skill| format!("/{} - {}", skill.name, skill.description))
            .collect();
        SlashDisposition::Handled {
            output: lines.join("\n"),
        }
    }
}

fn format_compaction_outcome(outcome: CompactionOutcome) -> String {
    match outcome {
        CompactionOutcome::Pending => t!(acp_strings::COMPACTION_PENDING).to_string(),
        CompactionOutcome::NothingToCompact => t!(acp_strings::COMPACTION_NOOP).to_string(),
        CompactionOutcome::Compacted { .. } => t!(acp_strings::COMPACTION_DONE).to_string(),
        CompactionOutcome::Failed { reason } => {
            t!(acp_strings::COMPACTION_FAILED, reason = reason.as_str()).to_string()
        }
    }
}
