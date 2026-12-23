use std::{num::NonZeroU16, path::PathBuf};

use lh_core::api::deep_research::{DeepResearchDepth, DeepResearchLaunch};
use lh_core::api::session::{EntryOrdinal, EntryPayload, SubtaskOutcome, SubtaskRequest, decode_entry};
use lh_core::api::storage::TimestampMs;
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

pub fn available_commands(catalog: &lh_core::api::skills::SkillCatalog) -> Vec<CommandDescriptor> {
    let mut items = Vec::new();
    let registered = registry();
    for &name in ACP_COMMANDS {
        if name == "session" {
            items.push(CommandDescriptor {
                name: "session".to_owned(),
                description: t!(super::strings::COMMAND_SESSION_DESCRIPTION).to_string(),
                input_hint: None,
            });
            continue;
        }
        if let Some(command) = registered.iter().find(|cmd| cmd.name == name) {
            let input_hint = match name {
                "export" => Some(t!(super::strings::HINT_EXPORT_ARGS).to_string()),
                "tree" => Some(t!(super::strings::HINT_TREE_ARGS).to_string()),
                _ => command_input_hint(command.args),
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
                output: t!(
                    super::strings::SESSION_INFO,
                    id = meta.id.as_str(),
                    title = meta
                        .title
                        .as_deref()
                        .unwrap_or(t!(super::strings::UNTITLED).as_ref()),
                    model = meta
                        .model
                        .as_deref()
                        .unwrap_or(t!(super::strings::DEFAULT_MODEL).as_ref())
                )
                .to_string(),
            },
            Err(error) => SlashDisposition::Failed {
                message: error.to_string(),
            },
        },
        "plan" => match runner.plan().await {
            Ok(entries) if entries.is_empty() => SlashDisposition::Handled {
                output: t!(super::strings::PLAN_EMPTY).to_string(),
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
                output: t!(
                    super::strings::CONTEXT_INFO,
                    sections = report.sections.len().to_string(),
                    tokens = report.total_estimated.to_string(),
                    window = report
                        .window
                        .map(|w| w.to_string())
                        .unwrap_or_else(|| t!(super::strings::UNKNOWN).to_string())
                )
                .to_string(),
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
                                t!(super::strings::TREE_EMPTY).to_string()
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
                        output: t!(
                            super::strings::TREE_LEAF_MOVED,
                            ordinal = ordinal.to_string()
                        )
                        .to_string(),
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
                    output: t!(super::strings::SUBTASK_PARKED).to_string(),
                },
                Ok(SubtaskOutcome::Recorded(report)) => SlashDisposition::Handled {
                    output: t!(
                        super::strings::SUBTASK_COMPLETED,
                        agent = report.agent.as_str(),
                        report = report.report.as_str()
                    )
                    .to_string(),
                },
                Ok(SubtaskOutcome::Detached(child)) => SlashDisposition::Handled {
                    output: t!(
                        super::strings::SUBTASK_DETACHED,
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
                    output: t!(super::strings::NO_SKILLS).to_string(),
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
            message: t!(super::strings::USE_MODEL_SELECTOR).to_string(),
        },
        "effort" | "thinking" => SlashDisposition::Failed {
            message: t!(super::strings::USE_EFFORT_SELECTOR).to_string(),
        },
        "login" | "connect" => SlashDisposition::Failed {
            message: t!(super::strings::USE_TERMINAL_LOGIN).to_string(),
        },
        "logout" => SlashDisposition::Failed {
            message: t!(super::strings::USE_LOGOUT).to_string(),
        },
        "new" | "resume" => SlashDisposition::Failed {
            message: t!(super::strings::USE_CLIENT_SESSION_CONTROLS).to_string(),
        },
        other => SlashDisposition::Failed {
            message: t!(super::strings::TUI_ONLY, name = other).to_string(),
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
    let mut markdown = format!(
        "{}\n\n",
        t!(super::strings::EXPORT_TITLE, id = session.id.as_str())
    );
    for entry in &entries {
        match decode_entry(entry) {
            EntryPayload::UserMessage(text) => {
                let display = crate::skills::display_text(&text);
                markdown.push_str(t!(super::strings::EXPORT_USER_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&display);
                markdown.push_str("\n\n");
            }
            EntryPayload::AssistantMessage(text) => {
                markdown.push_str(t!(super::strings::EXPORT_ASSISTANT_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&text);
                markdown.push_str("\n\n");
            }
            EntryPayload::PartialAssistant(partial) if !partial.text.trim().is_empty() => {
                markdown.push_str(t!(super::strings::EXPORT_ASSISTANT_HEADING).as_ref());
                markdown.push_str("\n\n");
                markdown.push_str(&partial.text);
                markdown.push_str("\n\n[interrupted]\n\n");
            }
            EntryPayload::ToolCall(call) => {
                markdown.push_str(&format!(
                    "{}\n\n```json\n{}\n```\n\n",
                    t!(
                        super::strings::EXPORT_TOOL_CALL_HEADING,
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
                        super::strings::EXPORT_TOOL_RESULT_HEADING,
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
                        super::strings::EXPORT_SUBTASK_HEADING,
                        agent = report.agent.as_str()
                    ),
                    lh_core::api::agents::render_subtask_report(&report)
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
            output: t!(
                super::strings::EXPORTED,
                path = target.display().to_string()
            )
            .to_string(),
        },
        Ok(Err(error)) => SlashDisposition::Failed {
            message: t!(super::strings::EXPORT_FAILED, error = error.to_string()).to_string(),
        },
        Err(error) => SlashDisposition::Failed {
            message: t!(super::strings::EXPORT_FAILED, error = error.to_string()).to_string(),
        },
    }
}

fn format_compaction_outcome(outcome: lh_core::api::session::CompactionOutcome) -> String {
    match outcome {
        lh_core::api::session::CompactionOutcome::Pending => t!(super::strings::COMPACTION_PENDING).to_string(),
        lh_core::api::session::CompactionOutcome::NothingToCompact => {
            t!(super::strings::COMPACTION_NOOP).to_string()
        }
        lh_core::api::session::CompactionOutcome::Compacted { .. } => {
            t!(super::strings::COMPACTION_DONE).to_string()
        }
        lh_core::api::session::CompactionOutcome::Failed { reason } => {
            t!(super::strings::COMPACTION_FAILED, reason = reason.as_str()).to_string()
        }
    }
}

fn command_input_hint(shape: ArgShape) -> Option<String> {
    match shape {
        ArgShape::None => None,
        ArgShape::Text => Some(t!(super::strings::HINT_ARGUMENTS).to_string()),
        ArgShape::Selection => Some(t!(super::strings::HINT_SELECTION).to_string()),
        ArgShape::ChoiceThenText => Some(t!(super::strings::HINT_CHOICE_ARGUMENTS).to_string()),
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
