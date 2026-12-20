use std::{num::NonZeroU16, path::PathBuf};

use lh_core::{
    DeepResearchDepth, DeepResearchLaunch, EntryOrdinal, EntryPayload, SubtaskOutcome,
    SubtaskRequest, TimestampMs, decode_entry,
};
use rust_i18n::t;

use crate::{
    commands::{ArgShape, find, parse, registry, strings},
    engine::now_ms,
    skills::slash_available,
};

use super::{domain::CommandDescriptor, runtime::AcpSession};

pub const ACP_COMMANDS: &[&str] = &[
    "session",
    "plan",
    "context",
    "compact",
    "btw",
    "tree",
    "deep-research",
    "subtask",
    "reload",
    "skills",
    "config",
    "export",
    "help",
];

pub enum SlashDisposition {
    NotSlash,
    Handled { output: String },
    Failed { message: String },
    ForwardPrompt { text: String },
}

pub fn available_commands(catalog: &lh_core::SkillCatalog) -> Vec<CommandDescriptor> {
    let mut items = Vec::new();
    let registered = registry();
    for &name in ACP_COMMANDS {
        if name == "session" {
            items.push(CommandDescriptor {
                name: "session".to_owned(),
                description: "show current session metadata".to_owned(),
                input_hint: None,
            });
            continue;
        }
        if let Some(command) = registered.iter().find(|cmd| cmd.name == name) {
            let input_hint = match name {
                "export" => Some("optional output path".to_owned()),
                "tree" => Some("optional entry ordinal (e.g. #4)".to_owned()),
                _ => command_input_hint(command.args).map(str::to_owned),
            };
            items.push(CommandDescriptor {
                name: command.name.to_owned(),
                description: t!(command.description_key).to_string(),
                input_hint,
            });
        }
    }
    let skill_hint = t!(crate::skills::strings::ARGS_HINT).to_string();
    for skill in catalog
        .summaries
        .iter()
        .filter(|skill| slash_available(&skill.name))
    {
        items.push(CommandDescriptor {
            name: skill.name.clone(),
            description: skill.description.clone(),
            input_hint: Some(skill_hint.clone()),
        });
    }
    items
}

pub async fn try_execute_slash(
    input: &str,
    session: &AcpSession,
    now: TimestampMs,
) -> SlashDisposition {
    let Some(invocation) = parse(input) else {
        return SlashDisposition::NotSlash;
    };
    if ACP_COMMANDS.contains(&invocation.name.as_str()) || find(&invocation.name).is_some() {
        return execute_command(&invocation.name, &invocation.args, session, now).await;
    }
    if !slash_available(&invocation.name) {
        return SlashDisposition::Failed {
            message: t!(strings::UNKNOWN, name = invocation.name.as_str()).to_string(),
        };
    }
    let root = session.workspace.root.clone();
    let cwd = session.cwd.clone();
    let home = session.workspace.home.clone();
    let skill_name = invocation.name.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        lh_core::bootstrap::load_skill(&root, Some(&cwd), Some(&home), &skill_name)
    })
    .await
    .ok()
    .flatten();
    let Some(skill) = loaded else {
        return SlashDisposition::Failed {
            message: t!(strings::UNKNOWN, name = invocation.name.as_str()).to_string(),
        };
    };
    if skill.body.trim().is_empty() {
        return SlashDisposition::Failed {
            message: t!(
                crate::skills::strings::EMPTY_BODY,
                name = invocation.name.as_str()
            )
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
    session: &AcpSession,
    now: TimestampMs,
) -> SlashDisposition {
    let trimmed = arguments.trim();
    let runner = &session.runner;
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
            let instructions = (!trimmed.is_empty()).then(|| trimmed.to_owned());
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
            let cancel = tokio_util::sync::CancellationToken::new();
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
                            .filter_map(|entry| match decode_entry(entry) {
                                EntryPayload::UserMessage(text)
                                | EntryPayload::AssistantMessage(text) => {
                                    let preview: String = text.chars().take(60).collect();
                                    Some(format!("#{} {preview}", entry.ordinal.0))
                                }
                                _ => None,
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
                match runner
                    .set_active_leaf(Some(EntryOrdinal(ordinal)), now)
                    .await
                {
                    Ok(()) => SlashDisposition::Handled {
                        output: format!("active leaf moved to entry #{ordinal}"),
                    },
                    Err(error) => SlashDisposition::Failed {
                        message: error.to_string(),
                    },
                }
            }
        }
        "deep-research" => {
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
            match runner.run_deep_research(launch, now).await {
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
        "reload" => match session.reload_workspace().await {
            Ok(summary) => SlashDisposition::Handled { output: summary },
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "skills" => {
            let catalog = session.skill_catalog().await;
            if catalog.summaries.is_empty() {
                SlashDisposition::Handled {
                    output: "no skills discovered".to_owned(),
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
            message:
                "use the ACP Model selector (session/set_config_option model) to change models"
                    .to_owned(),
        },
        "effort" | "thinking" => SlashDisposition::Failed {
            message:
                "use the ACP Reasoning effort selector (session/set_config_option thought_level)"
                    .to_owned(),
        },
        "login" | "connect" => SlashDisposition::Failed {
            message: "run `lh login` in a terminal or use ACP terminal authentication".to_owned(),
        },
        "logout" => SlashDisposition::Failed {
            message: "use ACP auth/logout or run `lh login` in a terminal".to_owned(),
        },
        "new" | "resume" => SlashDisposition::Failed {
            message: "use your ACP client's session controls to create or resume sessions"
                .to_owned(),
        },
        other => SlashDisposition::Failed {
            message: format!("/{other} is only available in the interactive TUI"),
        },
    }
}

async fn export_session_markdown(session: &AcpSession, raw_path: &str) -> SlashDisposition {
    let entries = match session.active_entries().await {
        Ok(entries) => entries,
        Err(error) => {
            return SlashDisposition::Failed {
                message: error.to_string(),
            };
        }
    };
    let target = if raw_path.is_empty() {
        session
            .workspace
            .root
            .join(format!("lh-session-{}.md", session.id))
    } else {
        let candidate = PathBuf::from(raw_path);
        if candidate.is_absolute() {
            candidate
        } else {
            session.cwd.join(candidate)
        }
    };
    let mut markdown = format!("# Session {}\n\n", session.id);
    for entry in &entries {
        match decode_entry(entry) {
            EntryPayload::UserMessage(text) => {
                let display = crate::skills::display_text(&text);
                markdown.push_str("## User\n\n");
                markdown.push_str(&display);
                markdown.push_str("\n\n");
            }
            EntryPayload::AssistantMessage(text) => {
                markdown.push_str("## Assistant\n\n");
                markdown.push_str(&text);
                markdown.push_str("\n\n");
            }
            EntryPayload::ToolCall(call) => {
                markdown.push_str(&format!(
                    "### Tool Call: `{}`\n\n```json\n{}\n```\n\n",
                    call.tool_name, call.arguments
                ));
            }
            EntryPayload::ToolResult(result) => {
                let body = result.bounded_output.as_deref().unwrap_or("");
                markdown.push_str(&format!(
                    "### Tool Result: `{}` ({:?})\n\n{}\n\n",
                    result.tool_name, result.execution_outcome, body
                ));
            }
            EntryPayload::SubtaskReport(report) => {
                markdown.push_str(&format!(
                    "### Subtask: `{}`\n\n{}\n\n",
                    report.agent,
                    lh_core::render_subtask_report(&report)
                ));
            }
            _ => {}
        }
    }
    let write_target = target.clone();
    match tokio::task::spawn_blocking(move || {
        if let Some(parent) = write_target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&write_target, markdown)
    })
    .await
    {
        Ok(Ok(())) => SlashDisposition::Handled {
            output: format!("exported transcript to {}", target.display()),
        },
        Ok(Err(error)) => SlashDisposition::Failed {
            message: format!("failed to export transcript: {error}"),
        },
        Err(error) => SlashDisposition::Failed {
            message: format!("failed to export transcript: {error}"),
        },
    }
}

fn format_compaction_outcome(outcome: lh_core::CompactionOutcome) -> String {
    match outcome {
        lh_core::CompactionOutcome::Pending => "compaction scheduled for the next turn".to_owned(),
        lh_core::CompactionOutcome::NothingToCompact => {
            "nothing to compact: recent conversation already fits the context budget".to_owned()
        }
        lh_core::CompactionOutcome::Compacted { .. } => "context compacted".to_owned(),
        lh_core::CompactionOutcome::Failed { reason } => format!("compaction failed: {reason}"),
    }
}

fn command_input_hint(shape: ArgShape) -> Option<&'static str> {
    match shape {
        ArgShape::None => None,
        ArgShape::Text => Some("arguments"),
        ArgShape::Selection => Some("selection"),
        ArgShape::ChoiceThenText => Some("choice and arguments"),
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
