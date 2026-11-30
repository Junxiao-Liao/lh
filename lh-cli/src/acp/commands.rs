use std::{
    num::NonZeroU16,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::{
    EntryKind, EntryOrdinal, ResearchDepth, ResearchLaunch, SessionRunner, SubtaskOutcome,
    SubtaskRequest, TimestampMs,
};
use rust_i18n::t;

use crate::{
    commands::{ArgShape, find, parse, registry, strings},
    engine::now_ms,
};

pub enum SlashDisposition {
    NotSlash,
    Handled { output: String },
    Failed { message: String },
    ForwardPrompt { text: String },
}

pub struct SlashContext<'a> {
    pub workspace_root: &'a Path,
    pub current_dir: &'a Path,
    pub home: &'a Path,
}

pub async fn try_execute_slash(
    input: &str,
    runner: &SessionRunner,
    now: TimestampMs,
    context: SlashContext<'_>,
) -> SlashDisposition {
    let Some(invocation) = parse(input) else {
        return SlashDisposition::NotSlash;
    };
    if find(&invocation.name).is_some() {
        return execute_command(&invocation.name, &invocation.args, runner, now).await;
    }
    if !crate::skills::slash_available(&invocation.name) {
        return SlashDisposition::Failed {
            message: t!(strings::UNKNOWN, name = invocation.name.as_str()).to_string(),
        };
    }
    let Some(skill) = lh_core::bootstrap::load_skill(
        context.workspace_root,
        Some(context.current_dir),
        Some(context.home),
        &invocation.name,
    ) else {
        return SlashDisposition::Failed {
            message: t!(strings::UNKNOWN, name = invocation.name.as_str()).to_string(),
        };
    };
    if skill.body.trim().is_empty() {
        return SlashDisposition::Failed {
            message: t!(crate::skills::strings::EMPTY_BODY, name = invocation.name.as_str())
                .to_string(),
        };
    }
    SlashDisposition::ForwardPrompt {
        text: crate::skills::expand_skill(&skill, &invocation.args),
    }
}

async fn execute_command(
    name: &str,
    arguments: &str,
    runner: &SessionRunner,
    now: TimestampMs,
) -> SlashDisposition {
    let trimmed = arguments.trim();
    match name {
        "session" => match runner.metadata().await {
            Ok(meta) => SlashDisposition::Handled {
                output: format!(
                    "session {} (title: {}, model: {})",
                    meta.id.as_str(),
                    meta.title.as_deref().unwrap_or("(untitled)"),
                    meta.model.as_deref().unwrap_or("(default)"),
                ),
            },
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "plan" => match runner.plan().await {
            Ok(entries) if entries.is_empty() => SlashDisposition::Handled {
                output: "session plan is empty".to_owned(),
            },
            Ok(entries) => {
                let lines: Vec<String> = entries
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| {
                        format!("{}. [{}] {}", index + 1, entry.status.as_str(), entry.content)
                    })
                    .collect();
                SlashDisposition::Handled {
                    output: lines.join("\n"),
                }
            }
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "context" => match runner.context_report().await {
            Ok(report) => SlashDisposition::Handled {
                output: format!(
                    "context sections: {}, estimated total tokens: {}, window: {}",
                    report.sections.len(),
                    report.total_estimated,
                    report
                        .window
                        .map(|w| w.to_string())
                        .unwrap_or_else(|| "unknown".to_owned()),
                ),
            },
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "compact" => {
            let instructions = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            };
            let mut clock = now_ms;
            match runner.request_compaction(instructions, &mut clock).await {
                Ok(outcome) => SlashDisposition::Handled {
                    output: format_compaction_outcome(outcome),
                },
                Err(error) => SlashDisposition::Failed {
                    message: error.to_string(),
                },
            }
        }
        "btw" => {
            if trimmed.is_empty() {
                return usage_failure(name);
            }
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let mut clock = now_ms;
            match runner.side_request(trimmed, tx, cancel, &mut clock).await {
                Ok(answer) => SlashDisposition::Handled {
                    output: answer.text.unwrap_or_default(),
                },
                Err(error) => SlashDisposition::Failed {
                    message: error.to_string(),
                },
            }
        }
        "tree" => {
            if trimmed.is_empty() {
                let limit = NonZeroU16::new(200).unwrap_or(NonZeroU16::MIN);
                match runner.history_page(None, limit).await {
                    Ok(entries) => {
                        let lines: Vec<String> = entries
                            .iter()
                            .filter(|entry| {
                                matches!(
                                    entry.kind,
                                    EntryKind::UserMessage | EntryKind::AssistantMessage
                                )
                            })
                            .map(|entry| {
                                let label = serde_json::from_str::<String>(&entry.payload)
                                    .unwrap_or_default();
                                let preview: String = label.chars().take(60).collect();
                                format!("#{} {preview}", entry.ordinal.0)
                            })
                            .collect();
                        SlashDisposition::Handled {
                            output: if lines.is_empty() {
                                "empty transcript".to_owned()
                            } else {
                                lines.join("\n")
                            },
                        }
                    }
                    Err(error) => SlashDisposition::Failed {
                        message: error.to_string(),
                    },
                }
            } else {
                let Ok(ordinal) = trimmed.trim_start_matches('#').parse::<i64>() else {
                    return usage_failure(name);
                };
                match runner.set_active_leaf(Some(EntryOrdinal(ordinal)), now).await {
                    Ok(()) => SlashDisposition::Handled {
                        output: format!("active leaf moved to entry #{ordinal}"),
                    },
                    Err(error) => SlashDisposition::Failed {
                        message: error.to_string(),
                    },
                }
            }
        }
        "research" => {
            if trimmed.is_empty() {
                return usage_failure(name);
            }
            let (depth, rest) = match trimmed.split_once(char::is_whitespace) {
                Some((head, tail)) => match ResearchDepth::parse(head.trim()) {
                    Some(depth) => (depth, tail.trim()),
                    None => (ResearchDepth::Standard, trimmed),
                },
                None => (ResearchDepth::Standard, trimmed),
            };
            if rest.is_empty() {
                return usage_failure(name);
            }
            let launch = ResearchLaunch {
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
            match runner.run_research(launch, now).await {
                Ok(outcome) => SlashDisposition::Handled {
                    output: outcome.report_markdown,
                },
                Err(error) => SlashDisposition::Failed {
                    message: error.to_string(),
                },
            }
        }
        "subtask" => {
            let Some((agent, brief)) = trimmed.split_once(char::is_whitespace) else {
                return usage_failure(name);
            };
            let brief = brief.trim();
            if brief.is_empty() {
                return usage_failure(name);
            }
            let request = SubtaskRequest {
                backend: None,
                agent: agent.trim().to_owned(),
                task: brief.to_owned(),
                label: None,
                model: None,
            };
            match runner.request_subtask(request, now).await {
                Ok(SubtaskOutcome::Pending) => SlashDisposition::Handled {
                    output: "subtask parked for next boundary".to_owned(),
                },
                Ok(SubtaskOutcome::Recorded(report)) => SlashDisposition::Handled {
                    output: format!("subtask {} completed: {}", report.agent, report.report),
                },
                Ok(SubtaskOutcome::Detached(child)) => SlashDisposition::Handled {
                    output: format!("subtask detached: {}", child.child_id.as_str()),
                },
                Ok(SubtaskOutcome::Refused(reason)) => SlashDisposition::Failed { message: reason },
                Err(error) => SlashDisposition::Failed {
                    message: error.to_string(),
                },
            }
        }
        "help" => {
            let acp_supported = [
                "session", "plan", "context", "compact", "btw", "tree", "research", "subtask",
                "help",
            ];
            let lines: Vec<String> = registry()
                .into_iter()
                .filter(|command| acp_supported.contains(&command.name))
                .map(|command| format!("/{} - {}", command.name, t!(command.description_key)))
                .collect();
            SlashDisposition::Handled {
                output: lines.join("\n"),
            }
        }
        other => SlashDisposition::Failed {
            message: format!("/{other} is only available in the interactive TUI"),
        },
    }
}

fn format_compaction_outcome(outcome: lh_core::CompactionOutcome) -> String {
    match outcome {
        lh_core::CompactionOutcome::Pending => {
            "compaction scheduled for the next turn".to_owned()
        }
        lh_core::CompactionOutcome::NothingToCompact => {
            "nothing to compact: recent conversation already fits the context budget".to_owned()
        }
        lh_core::CompactionOutcome::Compacted { .. } => "context compacted".to_owned(),
        lh_core::CompactionOutcome::Failed { reason } => format!("compaction failed: {reason}"),
    }
}

fn usage_failure(name: &str) -> SlashDisposition {
    let args = match find(name).map(|command| command.args) {
        Some(ArgShape::None) | None => "",
        Some(ArgShape::Text) => "<text>",
        Some(ArgShape::Selection) => "<selection>",
        Some(ArgShape::ChoiceThenText) => "<choice> <text>",
    };
    SlashDisposition::Failed {
        message: t!(strings::USAGE, name = name, args = args).to_string(),
    }
}
