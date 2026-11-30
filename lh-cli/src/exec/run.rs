use std::{
    io::{IsTerminal, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use lh_core::{
    ApplyModelKey, Credential, CredentialStore, EntryKind, ExecutionOutcome, FailClosedTrust,
    KeyEntry, ModelKey, ModelReference, ModelReviewer, ReviewerEffortKey, ReviewerModelKey,
    SessionCapabilities, SessionId, SharedConfiguration, ThinkingKey, ToolRegistry, ToolResult,
    TurnLoopError, bootstrap, payload_subtask_report, render_subtask_report, resolve_credential,
};
use rust_i18n::t;

use crate::{engine::now_ms, paths, strings};

use super::{
    args::{ExecOptions, ExecOutputMode, exit_code},
    deciders::{HeadlessAnswerer, HeadlessAsker},
    events::{HeadlessEventSink, current_execution_location},
    output::{
        BoundedChildOutput, BoundedTaskOutput, ExecErrorKind, ExecJsonResult, ExecJsonlEvent,
        ExecStatus, TypedExecError, redact_text, strip_ansi,
    },
};

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

pub async fn run(options: ExecOptions) -> i32 {
    let prompt = match resolve_prompt(options.prompt.as_deref()) {
        Ok(prompt) => prompt,
        Err(message) => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &message,
                exit_code::INVALID,
                &[],
            );
        }
    };
    let start = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(error) => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::INVALID,
                &[],
            );
        }
    };
    let workspace_root = match lh_core::resolve_workspace_root(&start) {
        Ok(root) if root.is_dir() => root,
        Ok(root) => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &format!("workspace root is not a directory: {}", root.display()),
                exit_code::INVALID,
                &[],
            );
        }
        Err(error) => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::INVALID,
                &[],
            );
        }
    };
    if let Err(error) = lh_core::ensure_state_tree(&workspace_root) {
        return emit_preflight_error(
            &options,
            String::new(),
            None,
            ExecStatus::Invalid,
            ExecErrorKind::Configuration,
            &error.to_string(),
            exit_code::INVALID,
            &[],
        );
    }

    let home = paths::home();
    let project = bootstrap::open_project_database(&workspace_root);
    let user = bootstrap::open_user_database(&home);
    let auth = bootstrap::open_auth_database(&home);
    let credentials = bootstrap::open_credential_store(auth);
    let catalog_store = bootstrap::open_catalog_store(&user);

    let extensions = bootstrap::load_extensions(
        &workspace_root,
        &home,
        &project,
        &options.explicit_extensions,
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await;
    let (providers, _provider_errors) = bootstrap::build_provider_set(&extensions);
    let catalog = bootstrap::build_catalog_fetcher(&user, &extensions);
    let login = bootstrap::build_openai_login(credentials.clone());

    let frontend_keys: Vec<KeyEntry> = bootstrap::extension_config_keys(&extensions);
    let writer = match bootstrap::open_configuration_writer(
        project.clone(),
        user.clone(),
        frontend_keys,
    )
    .await
    {
        Ok(writer) => writer,
        Err(error) => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::INVALID,
                &[],
            );
        }
    };
    let configuration = writer.configuration().clone();
    let shared_configuration = SharedConfiguration::new(configuration.clone());

    let model = match options
        .model
        .clone()
        .or_else(|| ModelKey::resolve(&configuration).map(|reference| reference.as_str().to_owned()))
    {
        Some(reference) => reference,
        None => {
            return emit_preflight_error(
                &options,
                String::new(),
                None,
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &t!(strings::EXEC_MISSING_MODEL),
                exit_code::INVALID,
                &[],
            );
        }
    };
    let reference = match ModelReference::parse(&model) {
        Some(reference) => reference,
        None => {
            return emit_preflight_error(
                &options,
                String::new(),
                Some(model),
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &t!(strings::EXEC_INVALID_MODEL),
                exit_code::INVALID,
                &[],
            );
        }
    };

    let (declaration, _model_id) = match providers.resolve_model(&reference) {
        Ok(resolved) => resolved,
        Err(error) => {
            return emit_preflight_error(
                &options,
                String::new(),
                Some(model),
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::INVALID,
                &[],
            );
        }
    };
    let mut secret_list = Vec::new();
    match preflight_credential(declaration, &credentials, &mut secret_list).await {
        Ok(()) => {}
        Err(message) => {
            return emit_preflight_error(
                &options,
                String::new(),
                Some(model),
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &message,
                exit_code::INVALID,
                &secret_list,
            );
        }
    }

    let session_id = match resolve_target_session(&workspace_root, options.session.as_deref()).await {
        Ok(id) => id,
        Err(message) => {
            return emit_preflight_error(
                &options,
                options.session.clone().unwrap_or_default(),
                Some(model),
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &message,
                exit_code::INVALID,
                &secret_list,
            );
        }
    };

    let secrets = Arc::new(secret_list);
    let provider = match bootstrap::build_provider(
        declaration.clone(),
        credentials.clone(),
        catalog.clone(),
        login.clone(),
    ) {
        Ok(provider) => Arc::new(provider),
        Err(error) => {
            return emit_preflight_error(
                &options,
                session_id.as_str().to_owned(),
                Some(model),
                ExecStatus::Invalid,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::INVALID,
                &secrets,
            );
        }
    };

    let reviewer_reference =
        ReviewerModelKey::resolve(&configuration).unwrap_or_else(|| reference.clone());
    let reviewer_provider = if reviewer_reference == reference {
        Arc::clone(&provider)
    } else {
        match providers.resolve_model(&reviewer_reference) {
            Ok((rev_decl, _)) => match bootstrap::build_provider(
                rev_decl.clone(),
                credentials.clone(),
                catalog.clone(),
                login.clone(),
            ) {
                Ok(built) => Arc::new(built),
                Err(error) => {
                    return emit_preflight_error(
                        &options,
                        session_id.as_str().to_owned(),
                        Some(model),
                        ExecStatus::Invalid,
                        ExecErrorKind::Configuration,
                        &error.to_string(),
                        exit_code::INVALID,
                        &secrets,
                    );
                }
            },
            Err(error) => {
                return emit_preflight_error(
                    &options,
                    session_id.as_str().to_owned(),
                    Some(model),
                    ExecStatus::Invalid,
                    ExecErrorKind::Configuration,
                    &error.to_string(),
                    exit_code::INVALID,
                    &secrets,
                );
            }
        }
    };
    let reviewer = Arc::new(ModelReviewer::new(
        reviewer_provider,
        reviewer_reference.as_str(),
        ReviewerEffortKey::resolve(&configuration).as_f64(),
    ));
    let (apply_provider, apply_model) = match ApplyModelKey::resolve(&configuration) {
        Some(apply_ref) => match providers.resolve_model(&apply_ref) {
            Ok((apply_decl, _)) => match bootstrap::build_provider(
                apply_decl.clone(),
                credentials.clone(),
                catalog.clone(),
                login.clone(),
            ) {
                Ok(built) => (
                    Some(Arc::new(built) as Arc<dyn lh_core::Provider>),
                    Some(apply_ref.as_str().to_owned()),
                ),
                Err(error) => {
                    return emit_preflight_error(
                        &options,
                        session_id.as_str().to_owned(),
                        Some(model),
                        ExecStatus::Invalid,
                        ExecErrorKind::Configuration,
                        &error.to_string(),
                        exit_code::INVALID,
                        &secrets,
                    );
                }
            },
            Err(error) => {
                return emit_preflight_error(
                    &options,
                    session_id.as_str().to_owned(),
                    Some(model),
                    ExecStatus::Invalid,
                    ExecErrorKind::Configuration,
                    &error.to_string(),
                    exit_code::INVALID,
                    &secrets,
                );
            }
        },
        None => (None, None),
    };

    let answerer = Arc::new(HeadlessAnswerer::new(Arc::clone(&secrets)));
    let asker = Arc::new(HeadlessAsker::new(Arc::clone(&secrets)));
    let events = Arc::new(HeadlessEventSink::new(
        options.output,
        options.quiet,
        Arc::clone(&secrets),
    ));

    let capabilities = SessionCapabilities {
        provider,
        reviewer,
        answerer: answerer.clone(),
        asker: asker.clone(),
        tools: ToolRegistry::new(),
        extensions: Some(lh_core::ExtensionRequest {
            home,
            explicit_paths: Vec::new(),
            trust: Arc::new(FailClosedTrust),
        }),
        current_dir: std::env::current_dir().ok(),
        events: events.clone(),
        model: model.clone(),
        thinking: ThinkingKey::resolve(&configuration).as_f64(),
        configuration: shared_configuration,
        catalog: catalog_store,
        apply_provider,
        apply_model,
        provider_factory: Some(bootstrap::build_provider_factory(
            providers,
            credentials,
            catalog,
            login,
        )),
    };

    let runner = match bootstrap::open_headless_runner(
        &workspace_root,
        project,
        &session_id,
        capabilities,
        options.allow_mutations,
        now_ms(),
    )
    .await
    {
        Ok(runner) => runner,
        Err(error) => {
            return emit_preflight_error(
                &options,
                session_id.as_str().to_owned(),
                Some(model),
                ExecStatus::Failed,
                ExecErrorKind::Configuration,
                &error.to_string(),
                exit_code::FAILURE,
                &secrets,
            );
        }
    };

    events.emit_jsonl(&ExecJsonlEvent::Start {
        session_id: session_id.as_str().to_owned(),
        model: Some(model.clone()),
        allow_mutations: options.allow_mutations,
        execution_location: current_execution_location(),
    });

    if let Err(error) = runner.submit(&prompt, now_ms()).await {
        runner.terminate_background(now_ms()).await;
        runner.end_session().await;
        return emit_preflight_error(
            &options,
            session_id.as_str().to_owned(),
            Some(model),
            ExecStatus::Failed,
            ExecErrorKind::Configuration,
            &error.to_string(),
            exit_code::FAILURE,
            &secrets,
        );
    }

    let interrupt = runner.interrupt();
    let sig_done = Arc::new(AtomicBool::new(false));
    let sig_flag = Arc::clone(&sig_done);
    let signal_task = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            sig_flag.store(true, Ordering::Relaxed);
            interrupt.request();
        }
    });

    let turn_result = runner.run_turns(&mut now_ms).await;
    signal_task.abort();
    runner.terminate_background(now_ms()).await;
    runner.end_session().await;

    let effective_model = Some(runner.model());
    let usage = runner.usage_totals().await.ok().map(Into::into);
    let branch_entries = runner.active_branch_entries().await.unwrap_or_default();
    let final_text = extract_final_assistant_text(&branch_entries, &secrets);
    let any_tool_failed = has_failed_tool_after_last_user(&branch_entries);
    let children = collect_bounded_children(&branch_entries, &secrets);
    let tasks = runner
        .background_tasks()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|task| BoundedTaskOutput {
            task_id: task.task_id.as_str().to_owned(),
            disposition: task.disposition.as_str(),
            state: task.state.as_str().to_owned(),
            label: redact_text(&strip_ansi(&task.label), &secrets),
            exit_code: task.exit_code,
        })
        .collect();

    let pending_approval = answerer.take_pending();
    let pending_question = asker.take_pending();

    let (status, reason, error, code) = match turn_result {
        Err(TurnLoopError::Interrupted) => (
            ExecStatus::Interrupted,
            Some(TurnLoopError::Interrupted.to_string()),
            Some(TypedExecError {
                kind: ExecErrorKind::Interruption,
                message: redact_text(&TurnLoopError::Interrupted.to_string(), &secrets),
            }),
            exit_code::INTERRUPTED,
        ),
        _ if sig_done.load(Ordering::Relaxed) => (
            ExecStatus::Interrupted,
            Some(TurnLoopError::Interrupted.to_string()),
            Some(TypedExecError {
                kind: ExecErrorKind::Interruption,
                message: redact_text(&TurnLoopError::Interrupted.to_string(), &secrets),
            }),
            exit_code::INTERRUPTED,
        ),
        Ok(_) if pending_question.is_some() => {
            let question_text = pending_question
                .as_ref()
                .map(|q| q.question.as_str())
                .unwrap_or("");
            let msg = format!("needs_input: {question_text}");
            (
                ExecStatus::NeedsInput,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::NeedsInput,
                    message: msg,
                }),
                exit_code::NEEDS_ACTION,
            )
        }
        Ok(_) if pending_approval.is_some() => {
            let approval_desc = pending_approval
                .as_ref()
                .map(|a| format!("{}: {}", a.action_kind, a.resource))
                .unwrap_or_default();
            let msg = format!("approval_required: {approval_desc}");
            (
                ExecStatus::ApprovalRequired,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::ApprovalRequired,
                    message: msg,
                }),
                exit_code::NEEDS_ACTION,
            )
        }
        Err(err) => {
            let clean = redact_text(&strip_ansi(&err.to_string()), &secrets);
            (
                ExecStatus::Failed,
                Some(clean.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::Provider,
                    message: clean,
                }),
                exit_code::FAILURE,
            )
        }
        Ok(_) if any_tool_failed && final_text.is_empty() => {
            let msg = "tool execution failed".to_owned();
            (
                ExecStatus::Failed,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::ToolFailure,
                    message: msg,
                }),
                exit_code::FAILURE,
            )
        }
        Ok(_) => (ExecStatus::Completed, None, None, exit_code::SUCCESS),
    };

    if let Some(ref typed_err) = error {
        events.emit_jsonl(&ExecJsonlEvent::Error {
            kind: typed_err.kind,
            message: typed_err.message.clone(),
        });
    }

    let result = ExecJsonResult {
        session_id: session_id.as_str().to_owned(),
        status,
        final_text: final_text.clone(),
        reason: reason.clone(),
        allow_mutations: options.allow_mutations,
        execution_location: current_execution_location(),
        model: effective_model,
        usage,
        children,
        tasks,
        pending_approval,
        pending_question,
        error,
    };

    match options.output {
        ExecOutputMode::Text => {
            if !final_text.is_empty() {
                println!("{final_text}");
            }
            if let Some(reason_text) = reason {
                events.emit_diagnostic(&reason_text);
            }
        }
        ExecOutputMode::Json => {
            if let Ok(encoded) = serde_json::to_string(&result) {
                println!("{}", redact_text(&strip_ansi(&encoded), &secrets));
            }
        }
        ExecOutputMode::Jsonl => {
            events.emit_jsonl(&ExecJsonlEvent::Result {
                result: Box::new(result),
            });
        }
    }

    code
}

fn resolve_prompt(arg_prompt: Option<&str>) -> Result<String, String> {
    let stdin = std::io::stdin();
    let piped_text = if stdin.is_terminal() {
        None
    } else {
        let mut buffer = String::new();
        stdin
            .lock()
            .read_to_string(&mut buffer)
            .map_err(|error| error.to_string())?;
        if buffer.trim().is_empty() {
            None
        } else {
            Some(buffer)
        }
    };
    match (arg_prompt, piped_text) {
        (Some(arg), Some(piped)) => {
            if arg.trim().is_empty() {
                Ok(piped)
            } else {
                Ok(format!("{arg}\n\n<stdin>\n{piped}\n</stdin>"))
            }
        }
        (None, None) => Err(t!(strings::EXEC_PROMPT_MISSING).to_string()),
        (Some(arg), None) => {
            if arg.trim().is_empty() {
                Err(t!(strings::EXEC_PROMPT_MISSING).to_string())
            } else {
                Ok(arg.to_owned())
            }
        }
        (None, Some(piped)) => Ok(piped),
    }
}

async fn resolve_target_session(
    workspace_root: &Path,
    session_arg: Option<&str>,
) -> Result<SessionId, String> {
    match session_arg {
        Some(raw) => {
            let id = SessionId::new(raw).map_err(|error| error.to_string())?;
            let existing = bootstrap::open_read_only_existing_session(workspace_root, &id)
                .await
                .map_err(|error| error.to_string())?;
            let Some(ro) = existing else {
                return Err(t!(strings::EXEC_SESSION_NOT_FOUND, id = raw).to_string());
            };
            let metadata = ro.metadata().await.map_err(|error| error.to_string())?;
            if metadata.parent.is_some() {
                return Err(t!(strings::EXEC_CHILD_SESSION_REJECTED, id = raw).to_string());
            }
            Ok(id)
        }
        None => {
            let seq = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
            let id = format!("s-{}-{seq}", now_ms().0);
            SessionId::new(id).map_err(|error| error.to_string())
        }
    }
}

async fn preflight_credential(
    declaration: &lh_core::ProviderDeclaration,
    credentials: &CredentialStore,
    secret_list: &mut Vec<String>,
) -> Result<(), String> {
    if declaration.auth.is_none() {
        return Ok(());
    }
    let stored = credentials
        .get(&declaration.id, declaration.auth.method_name())
        .await
        .map_err(|error| error.to_string())?;
    let env_name = declaration.auth.env_var_name(&declaration.id);
    let env = env_name.as_deref().and_then(|name| std::env::var(name).ok());
    if let Some(ref val) = env
        && !val.trim().is_empty()
    {
        secret_list.push(val.clone());
    }
    let credential = resolve_credential(&declaration.auth, stored, env).ok_or_else(|| {
        let base = t!(strings::EXEC_MISSING_CREDENTIAL, provider = declaration.id.as_str()).to_string();
        match env_name {
            Some(var) => format!("{base} (run /login or set {var})"),
            None => base,
        }
    })?;
    match credential {
        Credential::ApiKey { api_key } => secret_list.push(api_key.expose().to_owned()),
        Credential::Login(tokens) => {
            secret_list.push(tokens.access_token.expose().to_owned());
            secret_list.push(tokens.refresh_token.expose().to_owned());
        }
        Credential::None => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_preflight_error(
    options: &ExecOptions,
    session_id: String,
    model: Option<String>,
    status: ExecStatus,
    kind: ExecErrorKind,
    message: &str,
    code: i32,
    secrets: &[String],
) -> i32 {
    let clean = redact_text(&strip_ansi(message), secrets);
    match options.output {
        ExecOutputMode::Text => eprintln!("{clean}"),
        ExecOutputMode::Json => {
            let result = ExecJsonResult {
                session_id,
                status,
                final_text: String::new(),
                reason: Some(clean.clone()),
                allow_mutations: options.allow_mutations,
                execution_location: current_execution_location(),
                model,
                usage: None,
                children: Vec::new(),
                tasks: Vec::new(),
                pending_approval: None,
                pending_question: None,
                error: Some(TypedExecError {
                    kind,
                    message: clean,
                }),
            };
            if let Ok(encoded) = serde_json::to_string(&result) {
                println!("{encoded}");
            }
        }
        ExecOutputMode::Jsonl => {
            let result = ExecJsonResult {
                session_id: session_id.clone(),
                status,
                final_text: String::new(),
                reason: Some(clean.clone()),
                allow_mutations: options.allow_mutations,
                execution_location: current_execution_location(),
                model: model.clone(),
                usage: None,
                children: Vec::new(),
                tasks: Vec::new(),
                pending_approval: None,
                pending_question: None,
                error: Some(TypedExecError {
                    kind,
                    message: clean.clone(),
                }),
            };
            if let Ok(line) = serde_json::to_string(&ExecJsonlEvent::Error {
                kind,
                message: clean,
            }) {
                println!("{line}");
            }
            if let Ok(line) = serde_json::to_string(&ExecJsonlEvent::Result {
                result: Box::new(result),
            }) {
                println!("{line}");
            }
        }
    }
    code
}

fn extract_final_assistant_text(entries: &[lh_core::MessageEntry], secrets: &[String]) -> String {
    let last_user_idx = entries
        .iter()
        .rposition(|entry| entry.kind == EntryKind::UserMessage);
    let tail = match last_user_idx {
        Some(idx) => &entries[idx + 1..],
        None => entries,
    };
    let text = tail
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::AssistantMessage)
        .and_then(|entry| serde_json::from_str::<String>(&entry.payload).ok())
        .unwrap_or_default();
    redact_text(&strip_ansi(&text), secrets)
}

fn has_failed_tool_after_last_user(entries: &[lh_core::MessageEntry]) -> bool {
    let last_user_idx = entries
        .iter()
        .rposition(|entry| entry.kind == EntryKind::UserMessage);
    let tail = match last_user_idx {
        Some(idx) => &entries[idx + 1..],
        None => entries,
    };
    tail.iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .filter_map(|entry| serde_json::from_str::<ToolResult>(&entry.payload).ok())
        .any(|result| result.execution_outcome == ExecutionOutcome::Failed)
}

fn collect_bounded_children(
    entries: &[lh_core::MessageEntry],
    secrets: &[String],
) -> Vec<BoundedChildOutput> {
    let mut children = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload)
                    && let Some(child) = result.child
                {
                    children.push(BoundedChildOutput {
                        child_id: child.child_id.as_str().to_owned(),
                        agent: child.agent,
                        state: child.status.as_str().to_owned(),
                        model: Some(child.model),
                        bounded_report: result
                            .bounded_output
                            .as_deref()
                            .map(|text| redact_text(&strip_ansi(text), secrets)),
                    });
                }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = payload_subtask_report(&entry.payload) {
                    let rendered = render_subtask_report(&report);
                    children.push(BoundedChildOutput {
                        child_id: report.child_id.as_str().to_owned(),
                        agent: report.agent,
                        state: report.status.as_str().to_owned(),
                        model: None,
                        bounded_report: Some(redact_text(&strip_ansi(&rendered), secrets)),
                    });
                }
            }
            _ => {}
        }
    }
    children
}
