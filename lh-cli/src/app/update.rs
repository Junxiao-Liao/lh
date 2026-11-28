use lh_core::{Answer, ApprovalMode, AutoStudy, SessionEvent, ToolOutcome, WriteScope};
use rust_i18n::t;

use super::{effect::Effect, state::*};
use crate::{
    commands,
    composer::{Menu, MenuKind},
    config::{ConfigOutcome, ScopeChoice},
    keymap::Action,
    login::{LoginOutcome, ProviderChoice},
    modes::{self, StudyChoice, StudyPhase, strings as mode_strings},
    notifications::{self, NoticeKind},
    selection::Selection,
    terminal::{Input, Key},
    transcript::{Block, ToolStatus},
};

const DOUBLE_ESC_WINDOW_MS: u64 = 500;

pub enum Event {
    Input(Input),
    Engine(EngineMessage),
    Tick,
}

pub fn update(state: &mut AppState, event: Event) -> Vec<Effect> {
    match event {
        Event::Engine(message) => handle_engine(state, message),
        Event::Input(input) => handle_input(state, input),
        Event::Tick => Vec::new(),
    }
}

fn handle_engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Session { session, event } => {
            apply_session_event(state, &session, event)
        }
        EngineMessage::TurnFinished { session, outcome, sandbox_summary } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.running_turn = false;
                session_state.turn_started_ms = None;
                session_state.queued = 0;
                #[cfg(feature = "bundled")]
                {
                    session_state.sandbox_summary = sandbox_summary;
                }
                #[cfg(not(feature = "bundled"))]
                let _ = sandbox_summary;
                session_state.transcript.clear_streaming();
                match &outcome {
                    TurnOutcome::Failed(error) => {
                        session_state.transcript.push(Block::System { text: error.clone() });
                    }
                    TurnOutcome::Interrupted => {
                        session_state
                            .transcript
                            .push(Block::System { text: t!("app.interrupted").to_string() });
                    }
                    TurnOutcome::Completed(_) => {}
                }
            }
            let mut effects =
                notify(state, NoticeKind::TurnComplete, t!("notifications.turn_complete").to_string());
            let ensure_session = session.clone();
            if let StudyPhase::Learning { session: studying } = &state.study
                && studying == &session
            {
                match outcome {
                    TurnOutcome::Completed(_) => {
                        effects.push(Effect::LoadMemoryPresence { session });
                    }
                    TurnOutcome::Interrupted | TurnOutcome::Failed(_) => {
                        state.study = StudyPhase::Idle;
                        state.status_message =
                            Some(t!(mode_strings::STUDY_CANCELED).to_string());
                    }
                }
            }
            effects.push(Effect::EnsureTurn { session: ensure_session });
            effects
        }
        EngineMessage::Approval { request, answer } => {
            let view = crate::approval::ApprovalView::new(&request);
            state.overlay = Some(Overlay::Approval { view, answer });
            notify(state, NoticeKind::ActionRequired, t!("notifications.action_required").to_string())
        }
        EngineMessage::SessionsLoaded(listings) => {
            state.overlay = Some(Overlay::SessionPicker(crate::sessions::SessionPicker::new(listings)));
            Vec::new()
        }
        EngineMessage::AgentsLoaded(agents) => {
            state.overlay = Some(Overlay::Subtask(crate::subtask::SubtaskFlow::new(agents)));
            Vec::new()
        }
        EngineMessage::WorkflowsLoaded(files) => {
            state.overlay = Some(Overlay::Workflow(crate::workflows::WorkflowFlow::new(files)));
            Vec::new()
        }
        EngineMessage::SubtaskFinished { session, result } => {
            match result.map(|outcome| *outcome) {
                Ok(lh_core::SubtaskOutcome::Pending) => {
                    state.status_message = Some(t!("app.subtask_pending").to_string());
                }
                Ok(lh_core::SubtaskOutcome::Recorded(_)) => {
                    state.status_message = Some(t!("app.subtask_done").to_string());
                }
                Ok(lh_core::SubtaskOutcome::Detached(child)) => {
                    state.status_message = Some(
                        t!("app.subtask_detached", child_id = child.child_id.as_str()).to_string(),
                    );
                }
                Ok(lh_core::SubtaskOutcome::Refused(reason)) => {
                    state.status_message = Some(reason);
                }
                Err(error) => state.status_message = Some(error),
            }
            let _ = session;
            Vec::new()
        }
        EngineMessage::WorkflowFinished { session, result } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                match result {
                    Ok(outcome) => {
                        session_state.transcript.push(Block::System {
                            text: t!("app.workflow_result",
                                name = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                result = outcome.result.as_deref().unwrap_or("")
                            )
                            .to_string(),
                        });
                        state.status_message = None;
                    }
                    Err(error) => {
                        session_state.transcript.push(Block::System { text: error });
                        state.status_message = None;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::ResearchFinished { session, result } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                match result {
                    Ok(outcome) => {
                        let outcome = *outcome;
                        session_state.transcript.push(Block::System {
                            text: t!("app.research_result",
                                run_id = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                stop_reason = outcome.stop_reason.as_str(),
                                report = outcome.report_markdown.as_str()
                            )
                            .to_string(),
                        });
                        state.status_message = None;
                    }
                    Err(error) => {
                        session_state.transcript.push(Block::System { text: error });
                        state.status_message = None;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::ReadOnlyLoaded { session, blocks, model } => {
            let session_state = state
                .sessions
                .entry(session.clone())
                .or_insert_with(|| SessionState::new(&session, &model));
            session_state.read_only = true;
            session_state.model = model;
            session_state.transcript = crate::transcript::Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
            for block in blocks {
                session_state.transcript.push(block);
            }
            state.tabs.open(&session, "");
            state.overlay = None;
            Vec::new()
        }
        EngineMessage::TrustPrompt { name, summary, answer } => {
            let mut selection = crate::selection::Selection::new(vec![
                t!("app.trust_allow").to_string(),
                t!("app.trust_deny").to_string(),
            ]);
            selection.move_down();
            state.overlay = Some(Overlay::Trust {
                name,
                summary,
                answer,
                selection,
            });
            notify(state, NoticeKind::ActionRequired, t!("notifications.action_required").to_string())
        }
        EngineMessage::SessionOpened(_) => Vec::new(),
        EngineMessage::ModelsLoaded { provider, models } => {
            match models {
                Ok(models) => {
                    state.overlay = Some(Overlay::ModelPicker(crate::models::ModelPicker::new(&provider, models)));
                }
                Err(error) => state.status_message = Some(error),
            }
            Vec::new()
        }
        EngineMessage::ConfigLoaded { keys, grants, sandbox_range } => {
            let previous_message = match &mut state.overlay {
                Some(Overlay::Config(existing)) => existing.message.take(),
                _ => None,
            };
            let mut surface = crate::config::ConfigSurface::new(keys, grants, sandbox_range);
            surface.message = previous_message;
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            Vec::new()
        }
        EngineMessage::SubscriptionUrl { provider, url } => {
            match url {
                Ok(url) => {
                    if let Some(Overlay::Login(flow)) = &mut state.overlay {
                        flow.show_subscription(&provider, &url);
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = &mut state.overlay {
                        flow.message = Some(t!("login.failed", detail = error).to_string());
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::SubscriptionDone { provider, result } => {
            if let Some(Overlay::Login(flow)) = &mut state.overlay {
                flow.message = Some(match result {
                    Ok(()) => t!("login.signed_in", provider = provider.as_str()).to_string(),
                    Err(error) => t!("login.failed", detail = error).to_string(),
                });
            }
            Vec::new()
        }
        EngineMessage::CredentialDone { provider, result } => {
            if let Some(Overlay::Login(flow)) = &mut state.overlay {
                flow.message = Some(match result {
                    Ok(()) => t!("login.removed", provider = provider.as_str()).to_string(),
                    Err(error) => t!("login.failed", detail = error).to_string(),
                });
            }
            Vec::new()
        }
        EngineMessage::ConfigWritten(result) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                surface.message = Some(match result {
                    Ok(message) => message,
                    Err(error) => t!("config.write_failed", detail = error).to_string(),
                });
            }
            vec![Effect::LoadConfig]
        }
        EngineMessage::GrantRevoked(result) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                surface.message = Some(match result {
                    Ok(()) => t!("config.revoked").to_string(),
                    Err(error) => t!("config.revoke_failed", detail = error).to_string(),
                });
            }
            vec![Effect::LoadConfig]
        }
        EngineMessage::ModelSet(result) => {
            if let Err(error) = result {
                state.status_message = Some(error);
            }
            Vec::new()
        }
        EngineMessage::HistoryLoaded { session, blocks } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                for block in blocks {
                    session_state.transcript.push(block);
                }
            }
            Vec::new()
        }
        EngineMessage::TreeLoaded { entries, .. } => {
            let labels = entries.iter().map(|entry| entry.label.clone()).collect();
            state.overlay = Some(Overlay::Tree { entries, selection: Selection::new(labels) });
            Vec::new()
        }
        EngineMessage::Rewound(result) => {
            state.status_message = Some(match result {
                Ok(()) => t!("app.rewound").to_string(),
                Err(error) => error,
            });
            Vec::new()
        }
        EngineMessage::PlanLoaded { entries, .. } => {
            state.overlay = Some(Overlay::Plan(Box::new(crate::plans::PlanEditor::new(entries))));
            Vec::new()
        }
        EngineMessage::PlanWritten(result) => {
            if let Err(error) = result {
                if let Some(Overlay::Plan(editor)) = &mut state.overlay {
                    editor.message = Some(error);
                } else {
                    state.status_message = Some(error);
                }
            }
            Vec::new()
        }
        EngineMessage::BtwDelta { session, text } => {
            if state.tabs.active_id() == Some(session.as_str())
                && let Some(Overlay::Btw(overlay)) = &mut state.overlay
            {
                overlay.delta(&text);
            }
            Vec::new()
        }
        EngineMessage::BtwFinished { session, result } => {
            if let Some(session_state) = state.sessions.get_mut(&session)
                && let Ok(answer) = &result
                && let Some(usage) = answer.usage
            {
                session_state.generation.record(usage.output, answer.duration_ms);
            }
            if state.tabs.active_id() == Some(session.as_str())
                && let Some(Overlay::Btw(overlay)) = &mut state.overlay
            {
                match result {
                    Ok(answer) => overlay.finish(answer.text, None),
                    Err(error) => overlay.finish(None, Some(error)),
                }
            }
            Vec::new()
        }
        EngineMessage::ContextLoaded { report, .. } => {
            match report {
                Ok(report) => {
                    state.overlay = Some(Overlay::Context { report: Box::new(report), scroll: 0 });
                }
                Err(error) => state.status_message = Some(error),
            }
            Vec::new()
        }
        EngineMessage::TaskOutputLoaded { session, task_id, output } => {
            if state.tabs.active_id() == Some(session.as_str()) {
                match output {
                    Ok(output) => {
                        state.overlay = Some(Overlay::TaskOutput { task_id, output, scroll: 0 });
                    }
                    Err(error) => state.status_message = Some(error),
                }
            }
            Vec::new()
        }
        EngineMessage::CompactionRequested { result, .. } => {
            state.status_message = Some(match result {
                Ok(lh_core::CompactionOutcome::Pending) => t!("app.compaction_pending").to_string(),
                Ok(lh_core::CompactionOutcome::NothingToCompact) => t!("app.nothing_to_compact").to_string(),
                Ok(lh_core::CompactionOutcome::Failed { reason }) => reason,
                Ok(lh_core::CompactionOutcome::Compacted { .. }) => return Vec::new(),
                Err(error) => error,
            });
            Vec::new()
        }
        EngineMessage::MemoryPresence { session, present } => {
            match state.study.clone() {
                StudyPhase::Checking { session: checking } if checking == session => {
                    if modes::study_required(ApprovalMode::Auto, present, state.auto_study) {
                        state.study = StudyPhase::Offering { session: session.clone() };
                        state.overlay =
                            Some(Overlay::StudyOffer(modes::StudyOffer::new(session)));
                        Vec::new()
                    } else {
                        state.study = StudyPhase::Idle;
                        vec![write_mode(state, ApprovalMode::Auto)]
                    }
                }
                StudyPhase::Learning { session: studying } if studying == session => {
                    if present {
                        state.study = StudyPhase::Idle;
                        let effect = write_mode(state, ApprovalMode::Auto);
                        state.status_message =
                            Some(t!(mode_strings::STUDY_COMPLETED).to_string());
                        vec![effect]
                    } else {
                        state.status_message =
                            Some(t!(mode_strings::STUDY_NO_ENTRIES).to_string());
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            }
        }
        EngineMessage::FilesLoaded(files) => {
            if let Some(session) = state.active_session_mut()
                && let Some(menu) = session.menu.as_mut()
                    && menu.kind == MenuKind::Files {
                        menu.selection = Selection::new(files);
                    }
            Vec::new()
        }
    }
}

fn apply_session_event(state: &mut AppState, session: &str, event: SessionEvent) -> Vec<Effect> {
    let mut effects = Vec::new();
    let Some(session_state) = state.sessions.get_mut(session) else {
        return effects;
    };
    match event {
        SessionEvent::TurnStarted => {
            session_state.running_turn = true;
        }
        SessionEvent::RequestCompleted { usage, duration_ms, .. } => {
            if let Some(usage) = usage {
                session_state.generation.record(usage.output, duration_ms);
            }
        }
        SessionEvent::CompactionCompleted { .. } => {
            session_state
                .transcript
                .push(Block::System { text: t!("app.compacted").to_string() });
        }
        SessionEvent::CompactionFailed { message } => {
            session_state.transcript.push(Block::System {
                text: t!("app.compaction_failed", message = message.as_str()).to_string(),
            });
        }
        SessionEvent::AssistantTextDelta { delta } => {
            session_state.transcript.assistant_text_delta(&delta);
        }
        SessionEvent::AssistantThinkingDelta { delta } => {
            session_state.transcript.assistant_thinking_delta(&delta);
        }
        SessionEvent::ToolCallDelta { .. } => {}
        SessionEvent::AssistantMessage { text, .. } => {
            session_state.transcript.commit_assistant_message(text);
        }
        SessionEvent::ToolCallStarted { call_id, tool_name, operation, .. } => {
            session_state.transcript.clear_streaming();
            session_state.transcript.tool_started(&call_id, &tool_name, &operation);
        }
        SessionEvent::ToolProgress { call_id, output_tail } => {
            session_state.transcript.tool_progress(&call_id, &output_tail);
        }
        SessionEvent::ToolResultStored { call_id, tool_name, outcome, bounded_output, output_file, duration_ms, .. } => {
            if tool_name == "memory"
                && matches!(outcome, ToolOutcome::Completed)
                && let Some(notice) = &bounded_output
            {
                session_state
                    .transcript
                    .push(Block::System { text: notice.clone() });
            }
            session_state.transcript.tool_finished(
                &call_id,
                tool_status(outcome),
                duration_ms,
                bounded_output,
                output_file,
            );
        }
        SessionEvent::TurnBoundary { .. } => {}
        SessionEvent::PlanUpdated { entries } => {
            session_state.transcript.plan_updated(entries);
        }
        SessionEvent::MemoryRebuildFailed { message } => {
            session_state.transcript.push(Block::System {
                text: t!("app.memory_rebuild_failed", message = message.as_str()).to_string(),
            });
        }
        SessionEvent::BackgroundTaskStarted { task } => {
            upsert_task(&mut session_state.tasks, task);
            state.footer.clamp(session_state.tasks.len());
        }
        SessionEvent::BackgroundTaskUpdated { task } => {
            upsert_task(&mut session_state.tasks, task);
            state.footer.clamp(session_state.tasks.len());
        }
        SessionEvent::BackgroundTaskCompleted { task, notification } => {
            session_state.tasks.retain(|existing| existing.task_id != task.task_id);
            state.footer.clamp(session_state.tasks.len());
            if !notification.is_empty() {
                session_state.transcript.push(Block::System { text: notification });
            }
            effects.push(Effect::EnsureTurn { session: session.to_owned() });
        }
        SessionEvent::BackgroundTaskStalled { task, notification } => {
            session_state.transcript.push(Block::System { text: notification });
            let _ = task;
            effects.push(Effect::EnsureTurn { session: session.to_owned() });
        }
        SessionEvent::SystemNotice { message } => {
            session_state.transcript.push(Block::System { text: message });
        }
        SessionEvent::ChildStarted { child } | SessionEvent::ChildUpdated { child } => {
            upsert_child(&mut session_state.children, child);
            state.footer.clamp(footer_count(session_state));
        }
        SessionEvent::ChildCompleted { child, notification } => {
            session_state.children.retain(|existing| existing.child_id != child.child_id);
            state.footer.clamp(footer_count(session_state));
            if !notification.is_empty() {
                session_state.transcript.push(Block::System { text: notification });
                effects.push(Effect::EnsureTurn { session: session.to_owned() });
            }
        }
        SessionEvent::SubtaskReportStored { agent, status, report, .. } => {
            session_state.transcript.push(Block::System {
                text: t!("app.subtask_report",
                    agent = agent.as_str(),
                    status = status.as_str(),
                    report = report.as_str()
                )
                .to_string(),
            });
        }
        SessionEvent::WorkflowStarted { workflow } | SessionEvent::WorkflowUpdated { workflow } => {
            state.status_message = Some(
                t!(
                    "app.workflow_progress",
                    name = workflow.name.as_str(),
                    phase = workflow.phase.as_deref().unwrap_or("")
                )
                .to_string(),
            );
        }
        SessionEvent::WorkflowCompleted { workflow, notification } => {
            state.status_message = None;
            if !notification.is_empty() {
                session_state.transcript.push(Block::System { text: notification });
                effects.push(Effect::EnsureTurn { session: session.to_owned() });
            }
            let _ = workflow;
        }
        SessionEvent::ResearchStarted { research } | SessionEvent::ResearchUpdated { research } => {
            state.status_message = Some(
                t!("app.research_progress",
                    run_id = research.run_id.as_str(),
                    depth = research.depth.as_str(),
                    phase = research.phase.as_deref().unwrap_or(""),
                    spent = research.tokens_spent,
                    budget = research.token_budget
                )
                .to_string(),
            );
        }
        SessionEvent::ResearchCompleted { research, notification } => {
            state.status_message = None;
            if !notification.is_empty() {
                session_state.transcript.push(Block::System { text: notification });
            }
            let _ = research;
        }
    }
    effects
}

fn upsert_child(children: &mut Vec<lh_core::ChildSummary>, child: lh_core::ChildSummary) {
    if let Some(existing) = children.iter_mut().find(|existing| existing.child_id == child.child_id) {
        *existing = child;
    } else {
        children.push(child);
    }
}

pub fn footer_count(session: &SessionState) -> usize {
    session.tasks.len() + session.children.len()
}

fn upsert_task(tasks: &mut Vec<lh_core::TaskSummary>, task: lh_core::TaskSummary) {
    if let Some(existing) = tasks.iter_mut().find(|existing| existing.task_id == task.task_id) {
        *existing = task;
    } else {
        tasks.push(task);
    }
}

fn tool_status(outcome: ToolOutcome) -> ToolStatus {
    match outcome {
        ToolOutcome::Completed => ToolStatus::Completed,
        ToolOutcome::Running => ToolStatus::Background,
        ToolOutcome::Failed => ToolStatus::Failed,
        ToolOutcome::Rejected => ToolStatus::Rejected,
        ToolOutcome::Interrupted => ToolStatus::Interrupted,
        ToolOutcome::Unknown => ToolStatus::Unknown,
    }
}

fn handle_input(state: &mut AppState, input: Input) -> Vec<Effect> {
    match input {
        Input::Resize(width, height) => {
            state.width = width;
            state.height = height;
            Vec::new()
        }
        Input::Focus(focused) => {
            state.terminal_focused = focused;
            Vec::new()
        }
        Input::Paste(text) => {
            state.last_empty_esc_ms = None;
            if state.overlay.is_none()
                && let Some(session) = state.active_session_mut() {
                    session.composer.insert(&text);
                }
            Vec::new()
        }
        Input::Key(key) => {
            if state.overlay.is_some() {
                state.last_empty_esc_ms = None;
                handle_overlay(state, key)
            } else {
                handle_composer(state, key)
            }
        }
    }
}

fn handle_overlay(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);
    match state.overlay.take() {
        Some(Overlay::Approval { mut view, answer }) => {
            match key {
                Key::Up => view.selection.move_up(),
                Key::Down => view.selection.move_down(),
                Key::Enter => {
                    let _ = answer.send(view.answer());
                    return Vec::new();
                }
                Key::Esc => {
                    let _ = answer.send(Answer::Reject);
                    return Vec::new();
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Approval { view, answer });
            Vec::new()
        }
        Some(Overlay::Subtask(mut flow)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::subtask::SubtaskOutcome::Launch { backend, agent, task } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            vec![Effect::RunSubtask { session, backend, agent, task }]
                        }
                        crate::subtask::SubtaskOutcome::Close => Vec::new(),
                        crate::subtask::SubtaskOutcome::None => {
                            state.overlay = Some(Overlay::Subtask(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Subtask(flow));
            Vec::new()
        }
        Some(Overlay::Workflow(mut flow)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::workflows::WorkflowOutcome::Launch { file, arguments } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            vec![Effect::RunWorkflow {
                                session,
                                name: file.name,
                                path: file.path,
                                origin: file.origin,
                                arguments,
                            }]
                        }
                        crate::workflows::WorkflowOutcome::Close => Vec::new(),
                        crate::workflows::WorkflowOutcome::None => {
                            state.overlay = Some(Overlay::Workflow(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Workflow(flow));
            Vec::new()
        }
        Some(Overlay::Research(mut flow)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::research::ResearchFlowOutcome::Launch { depth, question } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            let context_brief = state
                                .active_session()
                                .and_then(|s| s.transcript.last_assistant_text())
                                .map(str::to_owned);
                            vec![Effect::RunResearch {
                                session,
                                launch: Box::new(lh_core::ResearchLaunch {
                                    resume: None,
                                    question: Some(question),
                                    depth: Some(depth),
                                    context_brief,
                                    parent_session_id: None,
                                    parallel: None,
                                    token_budget: None,
                                    search_tools: None,
                                    fetch_tools: None,
                                }),
                            }]
                        }
                        crate::research::ResearchFlowOutcome::Close => Vec::new(),
                        crate::research::ResearchFlowOutcome::None => {
                            state.overlay = Some(Overlay::Research(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Research(flow));
            Vec::new()
        }
        Some(Overlay::Trust { name, summary, answer, mut selection }) => {
            match key {
                Key::Up => selection.move_up(),
                Key::Down => selection.move_down(),
                Key::Enter => {
                    let _ = answer.send(selection.selected_index() == Some(0));
                    return Vec::new();
                }
                Key::Esc => {
                    let _ = answer.send(false);
                    return Vec::new();
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Trust { name, summary, answer, selection });
            Vec::new()
        }
        Some(Overlay::Help) => {
            if matches!(key, Key::Esc | Key::Enter) {
                Vec::new()
            } else {
                state.overlay = Some(Overlay::Help);
                Vec::new()
            }
        }
        Some(Overlay::Diff { diff, mut scroll }) => {
            match action {
                Some(Action::ScrollUp) | Some(Action::CursorUp) => scroll = scroll.saturating_sub(1),
                Some(Action::ScrollDown) | Some(Action::CursorDown) => scroll += 1,
                _ => {}
            }
            if matches!(key, Key::Esc) {
                Vec::new()
            } else {
                state.overlay = Some(Overlay::Diff { diff, scroll });
                Vec::new()
            }
        }
        Some(Overlay::SessionPicker(mut picker)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => picker.move_up(),
                Key::Down => picker.move_down(),
                Key::Enter => {
                    if let Some(listing) = picker.selected() {
                        let id = listing.id.as_str().to_owned();
                        return vec![Effect::OpenSession { id }];
                    }
                }
                Key::Char(character) => {
                    let mut filter = picker.selection.filter().to_owned();
                    filter.push(character);
                    picker.set_filter(&filter);
                }
                Key::Backspace => {
                    let mut filter = picker.selection.filter().to_owned();
                    filter.pop();
                    picker.set_filter(&filter);
                }
                _ => {}
            }
            state.overlay = Some(Overlay::SessionPicker(picker));
            Vec::new()
        }
        Some(Overlay::ModelPicker(mut picker)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => picker.move_up(),
                Key::Down => picker.move_down(),
                Key::Enter => {
                    if let Some(reference) = picker.selected_reference() {
                        let session = state.tabs.active_id().unwrap_or("").to_owned();
                        state.overlay = None;
                        return vec![Effect::SetModel { session, reference }];
                    }
                }
                Key::Char(character) => {
                    let mut filter = picker.selection.filter().to_owned();
                    filter.push(character);
                    picker.set_filter(&filter);
                }
                Key::Backspace => {
                    let mut filter = picker.selection.filter().to_owned();
                    filter.pop();
                    picker.set_filter(&filter);
                }
                _ => {}
            }
            state.overlay = Some(Overlay::ModelPicker(picker));
            Vec::new()
        }
        Some(Overlay::EffortPicker(mut picker)) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => picker.move_up(),
                Key::Down => picker.move_down(),
                Key::Enter => {
                    if let Some((label, value)) = picker.selected_value() {
                        state.status_message = Some(
                            t!("models.effort_set", label = label, value = value).to_string(),
                        );
                        return vec![Effect::WriteSetting {
                            key: "thinking".to_owned(),
                            value: value.to_owned(),
                            scope: WriteScope::Global,
                        }];
                    }
                }
                _ => {}
            }
            state.overlay = Some(Overlay::EffortPicker(picker));
            Vec::new()
        }
        Some(Overlay::Tree { entries, mut selection }) => {
            match key {
                Key::Esc => return Vec::new(),
                Key::Up => selection.move_up(),
                Key::Down => selection.move_down(),
                Key::Enter => {
                    if let Some(index) = selection.selected_index() {
                        let ordinal = entries[index].ordinal;
                        let session = state.tabs.active_id().unwrap_or("").to_owned();
                        return vec![Effect::Rewind { session, ordinal }];
                    }
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Tree { entries, selection });
            Vec::new()
        }
        Some(Overlay::StudyOffer(mut offer)) => {
            match key {
                Key::Esc => {
                    state.study = StudyPhase::Idle;
                    return Vec::new();
                }
                Key::Up => offer.selection.move_up(),
                Key::Down => offer.selection.move_down(),
                Key::Enter => {
                    let choice = offer.choice();
                    let session = offer.session.clone();
                    return match choice {
                        StudyChoice::Learn => start_study(state, session),
                        StudyChoice::NotNow => {
                            state.study = StudyPhase::Idle;
                            vec![write_mode(state, ApprovalMode::Auto)]
                        }
                        StudyChoice::Never => {
                            state.study = StudyPhase::Idle;
                            vec![
                                Effect::DismissAutoStudy,
                                write_mode(state, ApprovalMode::Auto),
                            ]
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::StudyOffer(offer));
            Vec::new()
        }
        Some(Overlay::Config(surface)) => handle_config(state, *surface, key, action),
        Some(Overlay::Login(flow)) => handle_login(state, flow, key),
        Some(Overlay::Plan(editor)) => handle_plan(state, *editor, key),
        Some(Overlay::Btw(mut overlay)) => {
            match key {
                Key::Esc => {
                    overlay.close();
                    return Vec::new();
                }
                Key::Enter => return Vec::new(),
                Key::Up => overlay.scroll_up(),
                Key::Down => overlay.scroll_down(),
                _ => {}
            }
            state.overlay = Some(Overlay::Btw(overlay));
            Vec::new()
        }
        Some(Overlay::Context { report, mut scroll }) => {
            match key {
                Key::Esc | Key::Enter => return Vec::new(),
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll += 1,
                _ => {}
            }
            state.overlay = Some(Overlay::Context { report, scroll });
            Vec::new()
        }
        Some(Overlay::TaskOutput { task_id, output, mut scroll }) => {
            match key {
                Key::Esc | Key::Enter => return Vec::new(),
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll += 1,
                _ => {}
            }
            state.overlay = Some(Overlay::TaskOutput { task_id, output, scroll });
            Vec::new()
        }
        None => Vec::new(),
    }
}

fn handle_plan(state: &mut AppState, mut editor: crate::plans::PlanEditor, key: Key) -> Vec<Effect> {
    if editor.edit.is_some() {
        match key {
            Key::Esc => {
                editor.cancel();
                state.overlay = Some(Overlay::Plan(Box::new(editor)));
                return Vec::new();
            }
            Key::Enter => {
                let outcome = editor.confirm_edit();
                return finish_plan(state, editor, outcome);
            }
            Key::Backspace => editor.edit_backspace(),
            Key::Char(character) => editor.edit_input(&character.to_string()),
            _ => {}
        }
        state.overlay = Some(Overlay::Plan(Box::new(editor)));
        return Vec::new();
    }
    let outcome = match key {
        Key::Esc => editor.cancel(),
        Key::Up => {
            editor.move_up();
            crate::plans::PlanOutcome::None
        }
        Key::Down => {
            editor.move_down();
            crate::plans::PlanOutcome::None
        }
        Key::Enter => {
            editor.start_edit();
            crate::plans::PlanOutcome::None
        }
        Key::Char(' ') => editor.cycle_status(),
        Key::Char('p') => editor.cycle_priority(),
        Key::Char('a') => editor.add_entry(),
        Key::Char('d') => editor.remove_entry(),
        _ => crate::plans::PlanOutcome::None,
    };
    finish_plan(state, editor, outcome)
}

fn finish_plan(state: &mut AppState, editor: crate::plans::PlanEditor, outcome: crate::plans::PlanOutcome) -> Vec<Effect> {
    match outcome {
        crate::plans::PlanOutcome::Write(entries) => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            vec![Effect::WritePlan { session, entries }]
        }
        crate::plans::PlanOutcome::Close => Vec::new(),
        crate::plans::PlanOutcome::None => {
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            Vec::new()
        }
    }
}

fn handle_config(state: &mut AppState, mut surface: crate::config::ConfigSurface, key: Key, action: Option<Action>) -> Vec<Effect> {
    if surface.edit.is_some() {
        match key {
            Key::Esc => {
                surface.cancel();
                state.overlay = Some(Overlay::Config(Box::new(surface)));
                return Vec::new();
            }
            Key::Enter => {
                let outcome = match &surface.edit {
                    Some(crate::config::ConfigEdit::NewKey { .. })
                    | Some(crate::config::ConfigEdit::Value { .. })
                    | Some(crate::config::ConfigEdit::Choice { .. }) => {
                        surface.confirm_value(state.scope_policy.remembered())
                    }
                    Some(crate::config::ConfigEdit::Scope { .. }) => surface.confirm_scope(),
                    None => ConfigOutcome::None,
                };
                return finish_config(state, surface, outcome);
            }
            Key::Up => surface.move_up(),
            Key::Down => surface.move_down(),
            Key::Backspace => surface.edit_backspace(),
            Key::Char(character) => surface.edit_input(&character.to_string()),
            _ => {}
        }
        state.overlay = Some(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }
    match key {
        Key::Esc => return Vec::new(),
        Key::Tab => surface.switch_view(),
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::Enter => {
            let outcome = match surface.view {
                crate::config::ConfigView::Keys => {
                    surface.start_edit();
                    ConfigOutcome::None
                }
                crate::config::ConfigView::Grants => surface.revoke_selected(),
            };
            return finish_config(state, surface, outcome);
        }
        _ => {
            let _ = action;
        }
    }
    state.overlay = Some(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn finish_config(state: &mut AppState, mut surface: crate::config::ConfigSurface, outcome: ConfigOutcome) -> Vec<Effect> {
    match outcome {
        ConfigOutcome::Write { key, value, scope } => {
            let _ = state.scope_policy.resolve(match scope {
                lh_core::WriteScope::Project => ScopeChoice::Project,
                lh_core::WriteScope::Global => ScopeChoice::Global,
            });
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::WriteConfig { key, value, scope }]
        }
        ConfigOutcome::Revoke(entry) => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::RevokeGrant(entry)]
        }
        ConfigOutcome::Close => Vec::new(),
        ConfigOutcome::None => {
            surface.message = None;
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            Vec::new()
        }
    }
}

fn handle_login(state: &mut AppState, mut flow: crate::login::LoginFlow, key: Key) -> Vec<Effect> {
    match key {
        Key::Esc => return Vec::new(),
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            let outcome = flow.confirm();
            return match outcome {
                LoginOutcome::StoreKey { provider_id, key } => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::StoreApiKey { provider: provider_id, key }]
                }
                LoginOutcome::Remove { provider_id, method } => {
                    vec![Effect::RemoveCredential { provider: provider_id, method }]
                }
                LoginOutcome::BeginSubscription { provider_id, method } => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::BeginSubscription { provider: provider_id, method }]
                }
                LoginOutcome::Close => Vec::new(),
                LoginOutcome::None => {
                    state.overlay = Some(Overlay::Login(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Login(flow));
    Vec::new()
}

fn handle_composer(state: &mut AppState, key: Key) -> Vec<Effect> {
    if key != Key::Esc {
        state.last_empty_esc_ms = None;
    }
    let action = state.keymap.resolve(key);
    if state.footer.focused {
        state.last_empty_esc_ms = None;
        let count = state.active_session().map(footer_count).unwrap_or(0);
        match key {
            Key::Esc => {
                state.footer.exit();
                return Vec::new();
            }
            Key::Up => {
                state.footer.move_up();
                return Vec::new();
            }
            Key::Down => {
                state.footer.move_down(count);
                return Vec::new();
            }
            Key::Enter => {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                let selection = state.footer.selection;
                let target = state.active_session().and_then(|session_state| {
                    match session_state.tasks.get(selection) {
                        Some(task) => Some(Effect::LoadTaskOutput {
                            session: session.clone(),
                            task_id: task.task_id.clone(),
                        }),
                        None => session_state
                            .children
                            .get(selection - session_state.tasks.len())
                            .map(|child| Effect::OpenChildSession {
                                id: child.child_id.as_str().to_owned(),
                            }),
                    }
                });
                return target.into_iter().collect();
            }
            _ => state.footer.exit(),
        }
    }
    if let Some(Action::BackgroundTask) = action {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::BackgroundCommand { session }];
    }
    if let Some(Action::Quit) = action
        && state.active_session().is_some_and(|session| session.composer.is_empty()) {
            return vec![Effect::Quit];
        }
    if let Some(Action::Interrupt) = action {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        if let StudyPhase::Learning { session: studying } = &state.study
            && studying == &session
        {
            state.study = StudyPhase::Idle;
            state.status_message = Some(t!(mode_strings::STUDY_CANCELED).to_string());
        }
        return vec![Effect::Interrupt { session }];
    }
    if let Some(Action::CycleMode) = action {
        return cycle_mode(state);
    }
    if let Some(Action::ToggleHelp) = action {
        state.overlay = Some(Overlay::Help);
        return Vec::new();
    }
    if let Some(Action::ReviewDiff) = action {
        let diff = state.active_session().and_then(|session| {
            session.transcript.blocks().iter().rev().find_map(|block| match block {
                Block::Tool { output: Some(output), .. } if crate::diff::is_unified_diff(output) => {
                    Some(crate::diff::parse(output))
                }
                _ => None,
            })
        });
        match diff {
            Some(diff) => state.overlay = Some(Overlay::Diff { diff, scroll: 0 }),
            None => state.status_message = Some(t!("app.no_diff").to_string()),
        }
        return Vec::new();
    }
    if let Some(Action::NextTab) = action {
        state.tabs.next();
        return Vec::new();
    }
    if let Some(Action::PreviousTab) = action {
        state.tabs.previous();
        return Vec::new();
    }
    if let Some(Action::CloseTab) = action {
        let id = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::CloseSession { id }];
    }

    if matches!(action, Some(Action::CursorDown))
        && let Some(session) = state.active_session()
        && session.composer.is_empty()
        && session.composer.at_last_line()
        && footer_count(session) > 0
    {
        let count = footer_count(session);
        state.footer.enter(count);
        return Vec::new();
    }

    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };

    if session.menu.is_some() {
        state.last_empty_esc_ms = None;
        return handle_menu(state, key);
    }

    match key {
        Key::Char('/') if session.composer.is_empty() => {
            session.menu = Some(Menu::commands(commands::names()));
            Vec::new()
        }
        Key::Char('@') if session.composer.is_empty() => {
            session.menu = Some(Menu::files(Vec::new()));
            vec![Effect::LoadFiles { prefix: String::new() }]
        }
        Key::Char(character) => {
            session.composer.insert_char(character);
            Vec::new()
        }
        Key::Enter => submit_composer(state),
        Key::Esc => {
            if !session.composer.is_empty() {
                session.composer.clear();
                state.last_empty_esc_ms = None;
                return Vec::new();
            }
            let now = crate::engine::now_ms().0 as u64;
            if state
                .last_empty_esc_ms
                .is_some_and(|previous| now.saturating_sub(previous) <= DOUBLE_ESC_WINDOW_MS)
            {
                state.last_empty_esc_ms = None;
                return execute_command(state, "tree", "");
            }
            state.last_empty_esc_ms = Some(now);
            Vec::new()
        }
        _ => {
            apply_editor_action(session, action);
            Vec::new()
        }
    }
}

fn handle_menu(state: &mut AppState, key: Key) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    let Some(menu) = session.menu.as_mut() else {
        return Vec::new();
    };
    match key {
        Key::Esc => {
            session.menu = None;
            Vec::new()
        }
        Key::Up => {
            menu.selection.move_up();
            Vec::new()
        }
        Key::Down => {
            menu.selection.move_down();
            Vec::new()
        }
        Key::Backspace => {
            let mut filter = menu.selection.filter().to_owned();
            filter.pop();
            if filter.is_empty() && menu.kind == MenuKind::Commands {
                session.menu = None;
            } else {
                menu.set_filter(&filter);
            }
            Vec::new()
        }
        Key::Char(character) => {
            let mut filter = menu.selection.filter().to_owned();
            filter.push(character);
            menu.set_filter(&filter);
            Vec::new()
        }
        Key::Enter => {
            let kind = menu.kind;
            let selected = menu.selection.selected_item().map(str::to_owned);
            session.menu = None;
            match (kind, selected) {
                (MenuKind::Commands, Some(name)) => {
                    let name = name
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_start_matches('/')
                        .to_owned();
                    session.composer.clear();
                    if commands::find(&name)
                        .is_some_and(|command| command.args == commands::ArgShape::Text)
                    {
                        session.composer.insert(&format!("/{name} "));
                        Vec::new()
                    } else {
                        execute_command(state, &name, "")
                    }
                }
                (MenuKind::Files, Some(path)) => {
                    session.composer.insert(&path);
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

fn apply_editor_action(session: &mut SessionState, action: Option<Action>) {
    let Some(action) = action else {
        return;
    };
    let editor = &mut session.composer;
    match action {
        Action::Newline => editor.newline(),
        Action::DeleteBackward => editor.backspace(),
        Action::DeleteForward => editor.delete_forward(),
        Action::DeleteWordBackward => editor.delete_word_backward(),
        Action::CursorLeft => editor.move_left(),
        Action::CursorRight => editor.move_right(),
        Action::CursorUp => {
            if editor.at_first_line() {
                editor.history_previous();
            } else {
                editor.move_up();
            }
        }
        Action::CursorDown => {
            if editor.at_last_line() {
                editor.history_next();
            } else {
                editor.move_down();
            }
        }
        Action::CursorWordLeft => editor.move_word_left(),
        Action::CursorWordRight => editor.move_word_right(),
        Action::CursorHome => editor.move_home(),
        Action::CursorEnd => editor.move_end(),
        Action::HistoryPrevious => editor.history_previous(),
        Action::HistoryNext => editor.history_next(),
        Action::Undo => editor.undo(),
        Action::Redo => editor.redo(),
        Action::ScrollUp => session.transcript.scroll_up(1),
        Action::ScrollDown => session.transcript.scroll_down(1),
        Action::PageUp => session.transcript.scroll_up(10),
        Action::PageDown => session.transcript.scroll_down(10),
        _ => {}
    }
}

fn submit_composer(state: &mut AppState) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    let text = session.composer.text();
    if text.trim().is_empty() {
        return Vec::new();
    }
    if let Some(invocation) = commands::parse(&text) {
        session.composer.clear();
        return execute_command(state, &invocation.name, &invocation.args);
    }
    if session.read_only {
        session.composer.clear();
        return Vec::new();
    }
    let id = session.id.clone();
    session.composer.submit();
    session.queued += 1;
    session.transcript.push(Block::User { text: text.clone() });
    vec![Effect::Submit { session: id, text }]
}

fn execute_command(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    let Some(command) = commands::find(name) else {
        state.status_message = Some(t!("command.unknown", name = name).to_string());
        return Vec::new();
    };
    match command.name {
        "help" => {
            state.overlay = Some(Overlay::Help);
            Vec::new()
        }
        "config" => vec![Effect::LoadConfig],
        "resume" => {
            let id = args.trim();
            if id.is_empty() {
                vec![Effect::LoadSessions]
            } else {
                vec![Effect::OpenSession { id: id.to_owned() }]
            }
        }
        "new" => vec![Effect::NewSession],
        "tree" => {
            if state.active_session().is_some_and(|session| session.running_turn) {
                state.status_message = Some(t!("app.tree_busy").to_string());
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadTree { session }]
        }
        "plan" => {
            if state.active_session().is_some_and(|session| session.read_only) {
                state.status_message = Some(t!("app.plan_read_only").to_string());
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadPlan { session }]
        }
        "btw" => {
            if args.trim().is_empty() {
                state.status_message = Some(t!(crate::btw::EMPTY_QUESTION).to_string());
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            state.overlay = Some(Overlay::Btw(Box::new(crate::btw::BtwOverlay::new(args, std::sync::Arc::clone(&cancel)))));
            vec![Effect::SideRequest { session, question: args.to_owned(), cancel }]
        }
        "context" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadContext { session }]
        }
        "learn-auto" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            start_study(state, session)
        }
        "compact" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            let instructions = if args.trim().is_empty() { None } else { Some(args.to_owned()) };
            vec![Effect::RequestCompaction { session, instructions }]
        }
        "model" => {
            let provider = state.current_provider.clone();
            vec![Effect::LoadModels { provider }]
        }
        "effort" => {
            let trimmed = args.trim();
            if trimmed.is_empty() {
                state.overlay = Some(Overlay::EffortPicker(crate::models::EffortPicker::new(
                    state.thinking,
                )));
                Vec::new()
            } else if let Some((label, value)) = crate::models::parse_effort_arg(trimmed) {
                state.status_message = Some(
                    t!("models.effort_set", label = label.as_str(), value = value.as_str())
                        .to_string(),
                );
                vec![Effect::WriteSetting {
                    key: "thinking".to_owned(),
                    value,
                    scope: WriteScope::Global,
                }]
            } else {
                state.status_message = Some(
                    t!("models.effort_invalid", value = trimmed).to_string(),
                );
                Vec::new()
            }
        }
        "login" => {
            state.overlay = Some(Overlay::Login(crate::login::LoginFlow::new(state.providers.clone(), false)));
            Vec::new()
        }
        "logout" => {
            state.overlay = Some(Overlay::Login(crate::login::LoginFlow::new(state.providers.clone(), true)));
            Vec::new()
        }
        "copy" => {
            let text = state.active_session().and_then(|session| session.transcript.last_assistant_text()).map(str::to_owned);
            match text {
                Some(text) => vec![Effect::Copy { text }],
                None => {
                    state.status_message = Some(t!("app.nothing_to_copy").to_string());
                    Vec::new()
                }
            }
        }
        "subtask" => vec![Effect::LoadAgents],
        "workflow" => vec![Effect::LoadWorkflows],
        "reload" => {
            if state.sessions.values().any(|session| session.running_turn) {
                state.status_message = Some(t!("app.reload_busy").to_string());
                return Vec::new();
            }
            vec![Effect::ReloadExtensions]
        }
        "research" => {
            match crate::research::parse_direct_args(args) {
                crate::research::DirectResearchArgs::OpenOverlay => {
                    state.overlay = Some(Overlay::Research(crate::research::ResearchFlow::new()));
                    Vec::new()
                }
                crate::research::DirectResearchArgs::Resume(raw_id) => {
                    match lh_core::ResearchRunId::new(raw_id.clone()) {
                        Ok(run_id) => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            vec![Effect::RunResearch {
                                session,
                                launch: Box::new(lh_core::ResearchLaunch {
                                    resume: Some(run_id),
                                    question: None,
                                    depth: None,
                                    context_brief: None,
                                    parent_session_id: None,
                                    parallel: None,
                                    token_budget: None,
                                    search_tools: None,
                                    fetch_tools: None,
                                }),
                            }]
                        }
                        Err(_) => {
                            state.status_message = Some(
                                t!("research.invalid_run_id", run_id = raw_id.as_str()).to_string(),
                            );
                            Vec::new()
                        }
                    }
                }
                crate::research::DirectResearchArgs::Launch { depth, question } => {
                    let session = state.tabs.active_id().unwrap_or("").to_owned();
                    let context_brief = state
                        .active_session()
                        .and_then(|s| s.transcript.last_assistant_text())
                        .map(str::to_owned);
                    vec![Effect::RunResearch {
                        session,
                        launch: Box::new(lh_core::ResearchLaunch {
                            resume: None,
                            question: Some(question),
                            depth,
                            context_brief,
                            parent_session_id: None,
                            parallel: None,
                            token_budget: None,
                            search_tools: None,
                            fetch_tools: None,
                        }),
                    }]
                }
            }
        }
        _ => Vec::new(),
    }
}

fn cycle_mode(state: &mut AppState) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let StudyPhase::Learning { session } = &state.study {
        effects.push(Effect::Interrupt { session: session.clone() });
        state.study = StudyPhase::Idle;
        state.status_message = Some(t!(mode_strings::STUDY_CANCELED).to_string());
    }
    let current = ApprovalMode::parse(&state.mode).unwrap_or_default();
    let next = modes::next(current, cfg!(feature = "bundled"));
    let Some(session) = state.tabs.active_id().map(str::to_owned) else {
        return effects;
    };
    if next == ApprovalMode::Auto {
        if !state.reviewer_model_configured {
            state.status_message = Some(t!(mode_strings::NEEDS_REVIEWER_MODEL).to_string());
            return effects;
        }
        if state.auto_study == AutoStudy::Never {
            effects.push(write_mode(state, ApprovalMode::Auto));
            return effects;
        }
        state.study = StudyPhase::Checking { session: session.clone() };
        effects.push(Effect::LoadMemoryPresence { session });
        return effects;
    }
    effects.push(write_mode(state, next));
    effects
}

fn start_study(state: &mut AppState, session: String) -> Vec<Effect> {
    if !state.reviewer_model_configured {
        state.status_message = Some(t!(mode_strings::NEEDS_REVIEWER_MODEL).to_string());
        return Vec::new();
    }
    if state.sessions.get(&session).is_some_and(|session| session.running_turn) {
        state.status_message = Some(t!(mode_strings::STUDY_BUSY).to_string());
        return Vec::new();
    }
    state.study = StudyPhase::Learning { session: session.clone() };
    let prompt = modes::prompt();
    if let Some(session_state) = state.sessions.get_mut(&session) {
        session_state.transcript.push(Block::User { text: prompt.clone() });
        session_state.queued += 1;
    }
    state.status_message = Some(t!(mode_strings::STUDY_STARTED).to_string());
    vec![Effect::Submit { session, text: prompt }]
}

fn write_mode(state: &mut AppState, mode: ApprovalMode) -> Effect {
    state.status_message = Some(t!(mode_strings::SWITCHED, mode = mode.as_str()).to_string());
    Effect::WriteSetting {
        key: "approval.mode".to_owned(),
        value: mode.as_str().to_owned(),
        scope: WriteScope::Project,
    }
}

fn notify(state: &mut AppState, kind: NoticeKind, message: String) -> Vec<Effect> {
    let now = crate::engine::now_ms().0 as u64;
    let _ = kind;
    if notifications::should_notify(state.notifications_enabled, state.terminal_focused, state.last_notification_ms, now) {
        state.last_notification_ms = Some(now);
        vec![Effect::Notify { message }]
    } else {
        Vec::new()
    }
}

pub fn provider_choices(declarations: &[lh_core::ProviderDeclaration]) -> Vec<ProviderChoice> {
    let mut choices: Vec<ProviderChoice> = declarations
        .iter()
        .map(|declaration| ProviderChoice {
            id: declaration.id.clone(),
            method: declaration.auth.method_name().to_owned(),
            is_login: declaration.auth.is_login(),
        })
        .collect();
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}