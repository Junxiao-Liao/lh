use lh_core::{ApprovalMode, AutoStudy, SessionEvent, ToolOutcome, WriteScope};
use rust_i18n::t;

use super::{effect::Effect, overlay_input, state::*};
use crate::{
    commands,
    composer::{Menu, MenuKind, detect_trigger},
    config::{ConfigPageId, ConfigRoute},
    keymap::Action,
    login::{LoginContinuation, ProviderChoice},
    models::{ModelPickerTarget, PickerContinuation},
    modes::{self, StudyPhase, strings as mode_strings},
    notifications::{self, NoticeKind},
    selection::Selection,
    terminal::{Input, Key, MouseAction},
    transcript::{Block, ToolStatus},
    ui::{HitTarget, ScrollZone, ScrollbarZone},
};

const DOUBLE_ESC_WINDOW_MS: u64 = 500;
const DOUBLE_CTRL_C_WINDOW_MS: u64 = 2000;

pub enum Event {
    Input(Input),
    Engine(EngineMessage),
    MouseClick { target: HitTarget, is_double: bool },
    MouseScroll { zone: Option<ScrollZone>, up: bool },
    ScrollbarSet {
        zone: ScrollbarZone,
        offset: usize,
        max_offset: usize,
    },
    Tick,
}

pub fn update(state: &mut AppState, event: Event) -> Vec<Effect> {
    match event {
        Event::Engine(message) => handle_engine(state, message),
        Event::Input(input) => handle_input(state, input),
        Event::MouseClick { target, is_double } => handle_mouse_click(state, target, is_double),
        Event::MouseScroll { zone, up } => handle_mouse_scroll(state, zone, up),
        Event::ScrollbarSet {
            zone,
            offset,
            max_offset,
        } => handle_scrollbar_set(state, zone, offset, max_offset),
        Event::Tick => {
            state.tick = state.tick.wrapping_add(1);
            state.clear_expired_toast();
            Vec::new()
        }
    }
}

fn handle_engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Session { session, event } => apply_session_event(state, &session, event),
        EngineMessage::TurnFinished {
            session,
            outcome,
            sandbox_summary,
        } => {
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
                        session_state.transcript.push_local_system(error.clone());
                    }
                    TurnOutcome::Interrupted => {
                        session_state
                            .transcript
                            .push_local_system(t!("app.interrupted").to_string());
                    }
                    TurnOutcome::Completed(_) => {}
                }
            }
            let mut effects = notify(
                state,
                NoticeKind::TurnComplete,
                t!("notifications.turn_complete").to_string(),
            );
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
                        state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
                    }
                }
            }
            effects.push(Effect::EnsureTurn {
                session: ensure_session,
            });
            effects
        }
        EngineMessage::SubmitFailed {
            session,
            text,
            error,
        } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.queued = session_state.queued.saturating_sub(1);
                session_state.transcript.pop_last_user_if(&text);
            }
            state.set_toast(error, ToastKind::Error);
            Vec::new()
        }
        EngineMessage::Approval { request, answer } => {
            let view = crate::approval::ApprovalView::new(&request, &state.workspace_root);
            if matches!(state.overlay, Some(Overlay::Approval { .. })) {
                state.pending_approvals.push_back((view, answer));
            } else {
                if let Some(open) = state.overlay.take() {
                    state.suspended_overlay = Some(Box::new(open));
                }
                state.overlay = Some(Overlay::Approval {
                    view,
                    answer,
                    scroll: 0,
                });
            }
            notify(
                state,
                NoticeKind::ActionRequired,
                t!("notifications.action_required").to_string(),
            )
        }
        EngineMessage::SessionsLoaded(listings) => {
            state.overlay = Some(Overlay::SessionPicker(crate::sessions::SessionPicker::new(
                listings,
            )));
            Vec::new()
        }
        EngineMessage::AgentsLoaded {
            agents,
            direct_args,
        } => {
            if let Some(args) = direct_args
                && let Some((agent_name, task)) = split_first_token(&args)
                && !task.is_empty()
                && let Some(found) = agents
                    .iter()
                    .find(|entry| entry.name.eq_ignore_ascii_case(agent_name))
            {
                if !found.enabled {
                    state.set_toast(
                        t!("subtask.disabled", agent = found.name.as_str()),
                        ToastKind::Warning,
                    );
                    return Vec::new();
                }
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                return vec![Effect::RunSubtask {
                    session,
                    backend: found.backend.clone(),
                    agent: found.name.clone(),
                    task: task.to_owned(),
                }];
            }
            state.overlay = Some(Overlay::Subtask(crate::subtask::SubtaskFlow::new(agents)));
            Vec::new()
        }
        EngineMessage::WorkflowsLoaded { files, direct_args } => {
            if let Some(args) = direct_args
                && let Some((workflow_name, rest)) = split_first_token(&args)
                && let Some(found) = files
                    .iter()
                    .find(|file| file.name.eq_ignore_ascii_case(workflow_name))
            {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                return vec![Effect::RunWorkflow {
                    session,
                    name: found.name.clone(),
                    path: found.path.clone(),
                    origin: found.origin,
                    arguments: rest.to_owned(),
                }];
            }
            state.overlay = Some(Overlay::Workflow(crate::workflows::WorkflowFlow::new(files)));
            Vec::new()
        }
        EngineMessage::SkillsLoaded(catalog) => {
            state.skills = catalog;
            if let Some(Overlay::Skills(view)) = &mut state.overlay {
                view.refresh(&state.skills);
            }
            let items = crate::skills::completion_items(&state.skills);
            for session in state.sessions.values_mut() {
                if let Some(menu) = session.menu.as_mut()
                    && menu.kind == MenuKind::Commands
                {
                    menu.replace_items(items.clone());
                }
            }
            Vec::new()
        }
        EngineMessage::SkillLoaded {
            session,
            name,
            args,
            typed,
            skill,
        } => finish_skill_command(state, &session, &name, &args, typed.as_deref(), skill),
        EngineMessage::SubtaskFinished { session, result } => {
            match result.map(|outcome| *outcome) {
                Ok(lh_core::SubtaskOutcome::Pending) => {
                    state.set_toast(t!("app.subtask_pending"), ToastKind::Info);
                }
                Ok(lh_core::SubtaskOutcome::Recorded(_)) => {
                    state.set_toast(t!("app.subtask_done"), ToastKind::Success);
                }
                Ok(lh_core::SubtaskOutcome::Detached(child)) => {
                    state.set_toast(
                        t!("app.subtask_detached", child_id = child.child_id.as_str()),
                        ToastKind::Info,
                    );
                }
                Ok(lh_core::SubtaskOutcome::Refused(reason)) => {
                    state.set_toast(reason, ToastKind::Warning);
                }
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
            let _ = session;
            Vec::new()
        }
        EngineMessage::WorkflowFinished { session, result } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                match result {
                    Ok(outcome) => {
                        session_state.transcript.push_local_system(
                            t!(
                                "app.workflow_result",
                                name = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                result = outcome.result.as_deref().unwrap_or("")
                            )
                            .to_string(),
                        );
                        state.toast = None;
                    }
                    Err(error) => {
                        session_state.transcript.push_local_system(error);
                        state.toast = None;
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
                        session_state.transcript.push_local_system(
                            t!(
                                "app.research_result",
                                run_id = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                stop_reason = outcome.stop_reason.as_str(),
                                report = outcome.report_markdown.as_str()
                            )
                            .to_string(),
                        );
                        state.toast = None;
                    }
                    Err(error) => {
                        session_state.transcript.push_local_system(error);
                        state.toast = None;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::ReadOnlyLoaded {
            session,
            blocks,
            model,
        } => {
            let title = first_user_title(&blocks);
            let session_state = state
                .sessions
                .entry(session.clone())
                .or_insert_with(|| SessionState::new(&session, &model));
            session_state.read_only = true;
            session_state.model = model;
            session_state.transcript =
                crate::transcript::Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
            for block in blocks {
                session_state.transcript.push(block);
            }
            state.tabs.open(&session, &title);
            state.overlay = None;
            Vec::new()
        }
        EngineMessage::TrustPrompt {
            name,
            summary,
            answer,
        } => {
            let mut selection = Selection::new(vec![
                t!("app.trust_allow").to_string(),
                t!("app.trust_deny").to_string(),
            ]);
            selection.move_down();
            state.overlay = Some(Overlay::Trust {
                name,
                summary,
                answer,
                selection,
                scroll: 0,
            });
            notify(
                state,
                NoticeKind::ActionRequired,
                t!("notifications.action_required").to_string(),
            )
        }
        EngineMessage::SessionOpened(_) => Vec::new(),
        EngineMessage::ModelsLoaded {
            target,
            scope,
            focus_effort,
            catalog,
        } => {
            let slot = target.slot();
            let active_model = match &state.overlay {
                Some(Overlay::ModelEffort(existing)) => existing.active_model.clone(),
                _ => match slot {
                    crate::models::ModelSlot::Primary => state
                        .active_session()
                        .map(|session| session.model.clone())
                        .filter(|model| model != "no model" && !model.is_empty()),
                    crate::models::ModelSlot::Reviewer => state.reviewer_model.clone(),
                    _ => None,
                },
            };
            let inherited_summary = slot.parent().and_then(|_| {
                state
                    .active_session()
                    .map(|session| session.model.clone())
                    .filter(|model| model != "no model" && !model.is_empty())
                    .map(|m| {
                        format!(
                            "{} · {}",
                            crate::models::short_model_name(&m),
                            crate::models::effort_label(state.thinking)
                        )
                    })
            });
            let (existing_filter, existing_scope) = match &state.overlay {
                Some(Overlay::ModelEffort(existing)) => {
                    (existing.search_editor.text(), Some(existing.scope))
                }
                _ => (String::new(), None),
            };
            let auto_mode_skip = matches!(target, ModelPickerTarget::AutoModeReviewer);
            let focus = if focus_effort {
                crate::models::ModelEffortStage::ChooseEffort
            } else {
                crate::models::ModelEffortStage::ChooseModel
            };
            let mut picker = crate::models::ModelEffortPicker::new(
                slot,
                active_model,
                inherited_summary,
                state.thinking,
                catalog.providers,
                catalog.warnings,
                catalog.entries,
                existing_scope.unwrap_or(scope),
                focus,
                target.continuation(),
            );
            picker.auto_mode_skip = auto_mode_skip;
            if !existing_filter.is_empty() {
                picker.filter_input(&existing_filter);
            }
            state.overlay = Some(Overlay::ModelEffort(Box::new(picker)));
            Vec::new()
        }
        EngineMessage::ConfigModelSlotLoaded {
            slot,
            scope,
            catalog,
        } => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay
                && let Some(crate::config::ConfigEdit::ModelEffort(picker)) = &mut surface.edit
                && picker.slot == slot
            {
                picker.scope = scope;
                picker.set_catalog(catalog.providers, catalog.warnings, catalog.entries);
            }
            Vec::new()
        }
        EngineMessage::OnboardingModelsLoaded { scope: _, catalog } => {
            let active_model = state
                .active_session()
                .map(|s| s.model.clone())
                .filter(|m| !m.is_empty() && m != "no model");
            let thinking = state.thinking;
            let flow = match &mut state.overlay {
                Some(Overlay::Onboarding(flow)) => Some(flow.as_mut()),
                _ => state.pending_onboarding.as_mut(),
            };
            if let Some(flow) = flow {
                if let Some(picker) = &mut flow.model_picker {
                    picker.scope = flow.scope;
                    picker.set_catalog(catalog.providers, catalog.warnings, catalog.entries);
                } else {
                    flow.set_model_picker(crate::models::ModelEffortPicker::new(
                        crate::models::ModelSlot::Primary,
                        active_model,
                        None,
                        thinking,
                        catalog.providers,
                        catalog.warnings,
                        catalog.entries,
                        flow.scope,
                        crate::models::ModelEffortStage::ChooseModel,
                        PickerContinuation::ReturnToOnboarding,
                    ));
                }
            }
            Vec::new()
        }
        EngineMessage::ModelWindowLoaded { session, window } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.ctx_window = window;
            }
            Vec::new()
        }
        EngineMessage::ConfigLoaded { snapshot, target } => {
            if let Some(target) = target {
                let route = if state.width >= 100 && matches!(target.route, ConfigRoute::Hub) {
                    ConfigRoute::Page(ConfigPageId::Models)
                } else {
                    target.route
                };
                let mut surface = crate::config::ConfigSurface::at_route(
                    *snapshot,
                    target.scope,
                    route,
                    target.onboarding_entry_page,
                );
                if let Some(message) = target.status_message {
                    surface.message = Some(message);
                    surface.message_is_error = false;
                }
                state.overlay = Some(Overlay::Config(Box::new(surface)));
            } else if let Some(Overlay::Config(existing)) = &mut state.overlay {
                existing.refresh(*snapshot);
            }
            Vec::new()
        }
        EngineMessage::CustomProviderCreated {
            provider,
            saved_path,
            result,
        } => match result {
            Ok(()) => {
                let continuation = login_continuation(state);
                state.current_provider = provider.clone();
                if let Some(Overlay::ExtensionSetup(flow)) = &mut state.overlay {
                    flow.status_message = Some((format!("Saved custom provider '{provider}' to {saved_path}"), false));
                    flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
                } else {
                    state.overlay = None;
                }
                let notice = format!(
                    "Saved custom provider extension '{provider}' to {saved_path} (reloading providers...)"
                );
                state.set_toast(notice.clone(), ToastKind::Success);
                if let Some(session) = state.active_session_mut() {
                    session.transcript.push_local_system(notice.clone());
                }
                let mut effects = vec![Effect::ReloadExtensions];
                apply_login_continuation(state, continuation, Some(notice), &mut effects);
                effects
            }
            Err(error) => {
                if let Some(Overlay::Login(flow)) = &mut state.overlay {
                    flow.message = Some(error);
                    flow.message_is_error = true;
                } else {
                    state.set_toast(error, ToastKind::Error);
                }
                Vec::new()
            }
        },
        EngineMessage::StarterExtensionCreated { name, result }
        | EngineMessage::ExtensionInstalled { name, result } => {
            let success = result.is_ok();
            let message = match result {
                Ok(path) => format!("extension {name} ready: {path}"),
                Err(error) => format!("extension {name} failed: {error}"),
            };
            if let Some(Overlay::ExtensionSetup(flow)) = &mut state.overlay {
                flow.status_message = Some((message.clone(), !success));
                flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
                Vec::new()
            } else if success {
                state.set_toast(message, ToastKind::Success);
                Vec::new()
            } else {
                state.set_toast(message, ToastKind::Error);
                Vec::new()
            }
            .into_iter()
            .chain(success.then_some(Effect::ReloadExtensions))
            .collect()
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
                        flow.message_is_error = true;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::SubscriptionDone { provider, result } => {
            let mut effects = Vec::new();
            match result {
                Ok(()) => {
                    let continuation = login_continuation(state);
                    state.current_provider = provider.clone();
                    mark_provider_configured(state, &provider);
                    effects.push(Effect::RefreshProviders);
                    let notice =
                        t!("login.signed_in", provider = provider.as_str()).to_string();
                    match continuation {
                        LoginContinuation::Close => {
                            if let Some(Overlay::Login(flow)) = &mut state.overlay {
                                flow.message = Some(notice);
                                flow.message_is_error = false;
                            }
                        }
                        other => {
                            state.overlay = None;
                            apply_login_continuation(state, other, Some(notice), &mut effects);
                        }
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = &mut state.overlay {
                        flow.message = Some(t!("login.failed", detail = error).to_string());
                        flow.message_is_error = true;
                    }
                }
            }
            effects
        }
        EngineMessage::CredentialStored { provider, result } => {
            let mut effects = Vec::new();
            match result {
                Ok(()) => {
                    let continuation = login_continuation(state);
                    state.current_provider = provider.clone();
                    mark_provider_configured(state, &provider);
                    state.overlay = None;
                    let notice = t!("login.stored", provider = provider.as_str()).to_string();
                    state.set_toast(notice.clone(), ToastKind::Success);
                    effects.push(Effect::RefreshProviders);
                    apply_login_continuation(state, continuation, Some(notice), &mut effects);
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = &mut state.overlay {
                        flow.message = Some(t!("login.failed", detail = error).to_string());
                        flow.message_is_error = true;
                    } else {
                        state.set_toast(error, ToastKind::Error);
                    }
                }
            }
            effects
        }
        EngineMessage::CredentialRemoved { provider, result } => {
            let mut effects = Vec::new();
            match result {
                Ok(()) => {
                    state.overlay = None;
                    state.set_toast(
                        t!("login.removed", provider = provider.as_str()),
                        ToastKind::Success,
                    );
                    effects.push(Effect::RefreshProviders);
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = &mut state.overlay {
                        flow.message = Some(t!("login.failed", detail = error).to_string());
                        flow.message_is_error = true;
                    } else {
                        state.set_toast(error, ToastKind::Error);
                    }
                }
            }
            effects
        }
        EngineMessage::ProvidersRefreshed(choices) => {
            state.providers = choices;
            Vec::new()
        }
        EngineMessage::ConfigWritten(result) => {
            match result {
                Ok(message) => {
                    if let Some(Overlay::Config(surface)) = &mut state.overlay {
                        surface.message = Some(message.clone());
                        surface.message_is_error = false;
                    }
                    set_onboarding_status_message(state, message, false);
                }
                Err(error) => {
                    let message = t!("config.write_failed", detail = error.as_str()).to_string();
                    if let Some(Overlay::Config(surface)) = &mut state.overlay {
                        surface.message = Some(message.clone());
                        surface.message_is_error = true;
                    }
                    set_onboarding_status_message(state, message, true);
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        EngineMessage::GrantRevoked(result) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                match result {
                    Ok(()) => {
                        surface.message = Some(t!("config.revoked").to_string());
                        surface.message_is_error = false;
                    }
                    Err(error) => {
                        surface.message =
                            Some(t!("config.revoke_failed", detail = error).to_string());
                        surface.message_is_error = true;
                    }
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        EngineMessage::ModelSet {
            reference,
            scope,
            result,
        } => {
            match result {
                Ok(()) => {
                    let message = format!("model set to {reference} (saved to {})", scope.as_str());
                    state.set_toast(message.clone(), ToastKind::Success);
                    set_onboarding_status_message(state, message, false);
                }
                Err(error) => {
                    state.set_toast(error.clone(), ToastKind::Error);
                    set_onboarding_status_message(state, error, true);
                }
            }
            Vec::new()
        }
        EngineMessage::HistoryLoaded { session, blocks } => {
            let title = first_user_title(&blocks);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.transcript =
                    crate::transcript::Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
                for block in blocks {
                    session_state.transcript.push(block);
                }
            }
            if !title.is_empty() {
                state.tabs.set_title(&session, &title);
            }
            Vec::new()
        }
        EngineMessage::TreeLoaded {
            entries,
            active_leaf,
            ..
        } => {
            if entries.is_empty() {
                state.set_toast("no conversation turns to rewind", ToastKind::Info);
                return Vec::new();
            }
            state.overlay = Some(Overlay::Tree(Box::new(crate::tree::TreeState::new(
                &entries,
                active_leaf,
            ))));
            Vec::new()
        }
        EngineMessage::Rewound {
            session,
            prefill,
            result,
        } => match result {
            Ok(()) => {
                if let Some(text) = prefill
                    && let Some(session_state) = state.sessions.get_mut(&session)
                {
                    session_state.composer.set_text(&text);
                }
                state.set_toast(t!("app.rewound"), ToastKind::Success);
                vec![Effect::ReloadHistory { session }]
            }
            Err(error) => {
                state.set_toast(error, ToastKind::Error);
                Vec::new()
            }
        },
        EngineMessage::PlanLoaded { entries, .. } => {
            state.overlay = Some(Overlay::Plan(Box::new(crate::plans::PlanEditor::new(
                entries,
            ))));
            Vec::new()
        }
        EngineMessage::PlanWritten(result) => {
            if result.is_ok() && let Some(Overlay::Plan(editor)) = &mut state.overlay {
                editor.message = Some(t!("app.plan_saved").to_string());
                editor.message_is_error = false;
            }
            if let Err(error) = result {
                if let Some(Overlay::Plan(editor)) = &mut state.overlay {
                    editor.message = Some(error);
                    editor.message_is_error = true;
                } else {
                    state.set_toast(error, ToastKind::Error);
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
                session_state
                    .generation
                    .record(usage.output, answer.duration_ms);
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
        EngineMessage::ContextLoaded { report, totals, .. } => {
            match report {
                Ok(report) => {
                    state.overlay = Some(Overlay::Context {
                        report,
                        totals: totals.map(|t| *t),
                        scroll: 0,
                    });
                }
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
            Vec::new()
        }
        EngineMessage::TaskOutputLoaded { session, output } => {
            if state.tabs.active_id() == Some(session.as_str()) {
                match output {
                    Ok(task) => {
                        state.overlay = Some(Overlay::TaskOutput { task, scroll: 0 });
                    }
                    Err(error) => state.set_toast(error, ToastKind::Error),
                }
            }
            Vec::new()
        }
        EngineMessage::CompactionRequested { result, .. } => {
            match result {
                Ok(lh_core::CompactionOutcome::Pending) => {
                    state.set_toast(t!("app.compaction_pending"), ToastKind::Info);
                }
                Ok(lh_core::CompactionOutcome::NothingToCompact) => {
                    state.set_toast(t!("app.nothing_to_compact"), ToastKind::Info);
                }
                Ok(lh_core::CompactionOutcome::Failed { reason }) => {
                    state.set_toast(reason, ToastKind::Error);
                }
                Ok(lh_core::CompactionOutcome::Compacted { .. }) => {}
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
            Vec::new()
        }
        EngineMessage::MemoryPresence { session, present } => match state.study.clone() {
            StudyPhase::Checking { session: checking } if checking == session => {
                if modes::study_required(ApprovalMode::Auto, present, state.auto_study) {
                    state.study = StudyPhase::Offering {
                        session: session.clone(),
                    };
                    state.overlay = Some(Overlay::StudyOffer(modes::StudyOffer::new(session)));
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
                    state.set_toast(t!(mode_strings::STUDY_COMPLETED), ToastKind::Success);
                    vec![effect]
                } else {
                    state.set_toast(t!(mode_strings::STUDY_NO_ENTRIES), ToastKind::Warning);
                    Vec::new()
                }
            }
            _ => Vec::new(),
        },
        EngineMessage::FilesLoaded {
            request_id,
            session,
            prefix,
            files,
        } => {
            if request_id != state.file_completion_request_id {
                return Vec::new();
            }
            let Some(session_state) = state.sessions.get_mut(&session) else {
                return Vec::new();
            };
            let trigger = detect_trigger(&session_state.composer);
            let valid = session_state.menu.as_ref().is_some_and(|menu| {
                menu.kind == MenuKind::Files
                    && menu.query == prefix
                    && menu.pending_file_request == Some(request_id)
            }) && trigger.as_ref().is_some_and(|trigger| {
                trigger.kind == MenuKind::Files && trigger.query == prefix
            });
            if valid && let Some(trigger) = trigger {
                session_state.menu = Some(Menu::files(files, &trigger));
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
        SessionEvent::RequestCompleted {
            usage, duration_ms, ..
        } => {
            session_state.record_request_usage(usage, duration_ms);
        }
        SessionEvent::CompactionCompleted { .. } => {
            session_state
                .transcript
                .push_compaction_divider(t!("app.compacted").to_string());
        }
        SessionEvent::CompactionFailed { message } => {
            session_state.transcript.push_local_system(
                t!("app.compaction_failed", message = message.as_str()).to_string(),
            );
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
        SessionEvent::ToolCallStarted {
            call_id,
            tool_name,
            operation,
            ..
        } => {
            session_state
                .transcript
                .tool_started(&call_id, &tool_name, &operation);
        }
        SessionEvent::ToolProgress {
            call_id,
            output_tail,
        } => {
            session_state
                .transcript
                .tool_progress(&call_id, &output_tail);
        }
        SessionEvent::ToolResultStored {
            call_id,
            tool_name,
            outcome,
            bounded_output,
            output_file,
            duration_ms,
            ..
        } => {
            if tool_name == "memory"
                && matches!(outcome, ToolOutcome::Completed)
                && let Some(notice) = &bounded_output
            {
                session_state.transcript.push_model_system(notice.clone());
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
            session_state.transcript.push_local_system(
                t!("app.memory_rebuild_failed", message = message.as_str()).to_string(),
            );
        }
        SessionEvent::BackgroundTaskStarted { task } => {
            upsert_task(&mut session_state.tasks, task);
            state.footer.clamp(footer_count(session_state));
        }
        SessionEvent::BackgroundTaskUpdated { task } => {
            upsert_task(&mut session_state.tasks, task);
            state.footer.clamp(footer_count(session_state));
        }
        SessionEvent::BackgroundTaskCompleted { task, notification } => {
            session_state
                .tasks
                .retain(|existing| existing.task_id != task.task_id);
            state.footer.clamp(footer_count(session_state));
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
            }
            effects.push(Effect::EnsureTurn {
                session: session.to_owned(),
            });
        }
        SessionEvent::BackgroundTaskStalled { task, notification } => {
            session_state.transcript.push_model_system(notification);
            let _ = task;
            effects.push(Effect::EnsureTurn {
                session: session.to_owned(),
            });
        }
        SessionEvent::SystemNotice { message } => {
            session_state.transcript.push_local_system(message);
        }
        SessionEvent::ChildStarted { child } | SessionEvent::ChildUpdated { child } => {
            upsert_child(&mut session_state.children, child);
            state.footer.clamp(footer_count(session_state));
        }
        SessionEvent::ChildCompleted {
            child,
            notification,
        } => {
            session_state
                .children
                .retain(|existing| existing.child_id != child.child_id);
            state.footer.clamp(footer_count(session_state));
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
                effects.push(Effect::EnsureTurn {
                    session: session.to_owned(),
                });
            }
        }
        SessionEvent::SubtaskReportStored {
            agent,
            status,
            report,
            ..
        } => {
            session_state.transcript.push_model_system(
                t!(
                    "app.subtask_report",
                    agent = agent.as_str(),
                    status = status.as_str(),
                    report = report.as_str()
                )
                .to_string(),
            );
        }
        SessionEvent::WorkflowStarted { workflow } | SessionEvent::WorkflowUpdated { workflow } => {
            state.set_sticky_toast(
                t!(
                    "app.workflow_progress",
                    name = workflow.name.as_str(),
                    phase = workflow.phase.as_deref().unwrap_or("")
                ),
                ToastKind::Info,
            );
        }
        SessionEvent::WorkflowCompleted {
            workflow,
            notification,
        } => {
            state.toast = None;
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
                effects.push(Effect::EnsureTurn {
                    session: session.to_owned(),
                });
            }
            let _ = workflow;
        }
        SessionEvent::ResearchStarted { research } | SessionEvent::ResearchUpdated { research } => {
            state.set_sticky_toast(
                t!(
                    "app.research_progress",
                    run_id = research.run_id.as_str(),
                    depth = research.depth.as_str(),
                    phase = research.phase.as_deref().unwrap_or(""),
                    spent = research.tokens_spent,
                    budget = research.token_budget
                ),
                ToastKind::Info,
            );
        }
        SessionEvent::ResearchCompleted {
            research,
            notification,
        } => {
            state.toast = None;
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
            }
            let _ = research;
        }
    }
    effects
}

fn upsert_child(children: &mut Vec<lh_core::ChildSummary>, child: lh_core::ChildSummary) {
    if let Some(existing) = children
        .iter_mut()
        .find(|existing| existing.child_id == child.child_id)
    {
        *existing = child;
    } else {
        children.push(child);
    }
}

pub fn footer_count(session: &SessionState) -> usize {
    session.tasks.len() + session.children.len()
}

fn upsert_task(tasks: &mut Vec<lh_core::TaskSummary>, task: lh_core::TaskSummary) {
    if let Some(existing) = tasks
        .iter_mut()
        .find(|existing| existing.task_id == task.task_id)
    {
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


fn toggle_copy_mode(state: &mut AppState) -> Vec<Effect> {
    if !state.alt_screen {
        return Vec::new();
    }
    state.copy_mode = !state.copy_mode;
    if state.copy_mode {
        state.drag_selection = None;
        state.screen_selection = None;
        state.set_toast(
            "Copy Mode on (native terminal selection enabled; press Ctrl+S to exit)",
            ToastKind::Info,
        );
        return vec![Effect::SetMouseCapture(false)];
    }
    state.set_toast("Copy Mode off", ToastKind::Info);
    vec![Effect::SetMouseCapture(true)]
}

fn handle_mouse_click(state: &mut AppState, target: HitTarget, is_double: bool) -> Vec<Effect> {
    match target {
        HitTarget::HeaderCopyMode => toggle_copy_mode(state),
        HitTarget::Tab(index) => {
            state.tabs.set_active(index);
            state.drag_selection = None;
            state.screen_selection = None;
            Vec::new()
        }
        HitTarget::TabClose(index) => {
            if state.tabs.len() > 1
                && let Some(entry) = state.tabs.entries().get(index)
            {
                return vec![Effect::CloseSession {
                    id: entry.id.clone(),
                }];
            }
            Vec::new()
        }
        HitTarget::Composer => Vec::new(),
        HitTarget::StatusMode => cycle_mode(state),
        HitTarget::StatusModel => execute_command(state, "model", ""),
        HitTarget::StatusContext => execute_command(state, "context", ""),
        HitTarget::StatusBrief => {
            state.brief_mode = !state.brief_mode;
            Vec::new()
        }
        HitTarget::StatusScrollBottom => {
            if let Some(session) = state.active_session_mut() {
                session.transcript.scroll_to_bottom();
            }
            Vec::new()
        }
        HitTarget::WelcomeCommand(command) => {
            if command == "?" {
                state.overlay = Some(Overlay::Help { scroll: 0 });
                return Vec::new();
            }
            if command == "@file" {
                if let Some(session) = state.active_session_mut() {
                    session.composer.insert_char('@');
                }
                return sync_inline_menu(state);
            }
            if let Some(name) = command.strip_prefix('/') {
                return execute_command(state, name, "");
            }
            Vec::new()
        }
        HitTarget::TaskFooterRow(index) => {
            let session_id = state.tabs.active_id().unwrap_or("").to_owned();
            let count = state.active_session().map(footer_count).unwrap_or(0);
            state.footer.enter(count);
            state.footer.selection = index.min(count.saturating_sub(1));
            let effect = state.active_session().and_then(|session_state| {
                match session_state.tasks.get(index) {
                    Some(task) => Some(Effect::LoadTaskOutput {
                        session: session_id.clone(),
                        task_id: task.task_id.clone(),
                    }),
                    None => session_state
                        .children
                        .get(index.saturating_sub(session_state.tasks.len()))
                        .map(|child| Effect::OpenChildSession {
                            id: child.child_id.as_str().to_owned(),
                        }),
                }
            });
            effect.into_iter().collect()
        }
        HitTarget::TasksFooterFocus => {
            let count = state.active_session().map(footer_count).unwrap_or(0);
            if count > 0 {
                state.footer.enter(count);
            }
            Vec::new()
        }
        HitTarget::MainKey(key) => handle_composer(state, key),
        HitTarget::CompletionItem(index) => {
            if let Some(menu) = state.active_session_mut().and_then(|session| session.menu.as_mut()) {
                menu.select_position(index);
            }
            accept_menu_item(state, true)
        }
        HitTarget::TranscriptToggleBlock(index) => {
            if let Some(session) = state.active_session_mut() {
                session.transcript.toggle_block_fold(index);
            }
            Vec::new()
        }
        HitTarget::ToastDismiss => {
            state.toast = None;
            Vec::new()
        }
        other => overlay_input::handle_overlay_click(state, other, is_double),
    }
}

fn handle_mouse_scroll(state: &mut AppState, zone: Option<ScrollZone>, up: bool) -> Vec<Effect> {
    match zone {
        Some(ScrollZone::CompletionMenu) => {
            if let Some(menu) = state.active_session_mut().and_then(|session| session.menu.as_mut()) {
                if up {
                    menu.move_up();
                } else {
                    menu.move_down();
                }
            }
        }
        Some(ScrollZone::TasksFooter) => {
            let len = state.active_session().map(footer_count).unwrap_or(0);
            if len > 0 {
                let current = state.footer.scroll_offset.unwrap_or(0);
                state.footer.scroll_offset = Some(if up {
                    current.saturating_sub(3)
                } else {
                    current.saturating_add(3).min(len.saturating_sub(1))
                });
            }
        }
        Some(ScrollZone::Transcript) => {
            if let Some(session) = state.active_session_mut() {
                if up {
                    session.transcript.scroll_up(3);
                } else {
                    session.transcript.scroll_down(3);
                }
            }
        }
        _ => {}
    }
    Vec::new()
}

fn handle_scrollbar_set(
    state: &mut AppState,
    zone: ScrollbarZone,
    offset: usize,
    max_offset: usize,
) -> Vec<Effect> {
    match zone {
        ScrollbarZone::Transcript => {
            if let Some(session) = state.active_session_mut() {
                session
                    .transcript
                    .set_scroll_offset(max_offset.saturating_sub(offset));
            }
        }
        ScrollbarZone::OverlayPrimary => overlay_input::set_overlay_primary_scroll(state, offset),
        ScrollbarZone::OverlayList => overlay_input::set_overlay_list_scroll(state, offset),
        ScrollbarZone::ConfigBody => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                if surface.edit.is_some() {
                    surface.set_editor_scroll(offset);
                } else {
                    surface.set_body_scroll(offset);
                }
            }
        }
        ScrollbarZone::ConfigRail => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                surface.set_rail_scroll(offset);
            }
        }
        ScrollbarZone::ConfigModelList => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                surface.set_model_list_scroll(offset);
            }
        }
        ScrollbarZone::CompletionMenu => {
            if let Some(menu) = state.active_session_mut().and_then(|session| session.menu.as_mut()) {
                menu.scroll_offset = Some(offset.min(max_offset));
            }
        }
        ScrollbarZone::TasksFooter => {
            state.footer.scroll_offset = Some(offset.min(max_offset));
        }
    }
    Vec::new()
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
            state.last_ctrl_c_ms = None;
            if state.overlay.is_some() {
                return overlay_input::handle_overlay_paste(state, &text);
            }
            if let Some(session) = state.active_session_mut() {
                session.composer.paste(&text);
                return sync_inline_menu(state);
            }
            Vec::new()
        }
        Input::Mouse(mouse) => {
            if state.overlay.is_some() {
                return overlay_input::handle_overlay_mouse(state, mouse.action);
            }
            match mouse.action {
                MouseAction::ScrollUp => {
                    if let Some(session) = state.active_session_mut() {
                        session.transcript.scroll_up(3);
                    }
                    Vec::new()
                }
                MouseAction::ScrollDown => {
                    if let Some(session) = state.active_session_mut() {
                        session.transcript.scroll_down(3);
                    }
                    Vec::new()
                }
                MouseAction::Down | MouseAction::Drag | MouseAction::Up | MouseAction::Move => Vec::new(),
            }
        }
        Input::Key(key) => {
            if key != Key::Esc {
                state.last_empty_esc_ms = None;
            }
            if !matches!(state.keymap.resolve(key), Some(Action::Interrupt)) {
                state.last_ctrl_c_ms = None;
            }
            if state.overlay.is_some() {
                overlay_input::handle_overlay(state, key)
            } else {
                handle_composer(state, key)
            }
        }
    }
}

fn handle_composer(state: &mut AppState, key: Key) -> Vec<Effect> {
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
                            .get(selection.saturating_sub(session_state.tasks.len()))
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

    if let Some(Action::ToggleCopyMode) = action {
        return toggle_copy_mode(state);
    }

    if let Some(Action::ToggleBrief) = action {
        state.brief_mode = !state.brief_mode;
        let label = if state.brief_mode {
            "brief mode (thinking & tools collapsed)"
        } else {
            "full mode (thinking & tools expanded)"
        };
        state.set_toast(label, ToastKind::Info);
        return Vec::new();
    }

    if let Some(Action::Redraw) = action {
        return vec![Effect::Redraw];
    }

    if let Some(Action::BackgroundTask) = action {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::BackgroundCommand { session }];
    }

    if let Some(Action::Quit) = action
        && state
            .active_session()
            .is_some_and(|session| session.composer.is_empty())
    {
        return vec![Effect::Quit];
    }

    if let Some(Action::Interrupt) = action {
        return handle_ctrl_c(state);
    }

    if let Some(Action::CycleMode) = action {
        return cycle_mode(state);
    }

    if let Some(Action::ToggleHelp) = action {
        state.overlay = Some(Overlay::Help { scroll: 0 });
        return Vec::new();
    }

    if let Some(Action::ReviewDiff) = action {
        let diff = state.active_session().and_then(|session| {
            session
                .transcript
                .blocks()
                .iter()
                .rev()
                .find_map(|block| match block {
                    Block::Tool {
                        output: Some(output),
                        ..
                    } if crate::diff::is_unified_diff(output) => Some(crate::diff::parse(output)),
                    _ => None,
                })
        });
        match diff {
            Some(diff) => state.overlay = Some(Overlay::Diff { diff, scroll: 0 }),
            None => state.set_toast(t!("app.no_diff"), ToastKind::Info),
        }
        return Vec::new();
    }

    if let Some(Action::NextTab) = action {
        state.tabs.next();
        state.drag_selection = None;
        return Vec::new();
    }
    if let Some(Action::PreviousTab) = action {
        state.tabs.previous();
        state.drag_selection = None;
        return Vec::new();
    }
    if let Some(Action::CloseTab) = action {
        let id = state.tabs.active_id().unwrap_or("").to_owned();
        return vec![Effect::CloseSession { id }];
    }

    if matches!(action, Some(Action::CursorDown))
        && let Some(session) = state.active_session()
        && session.menu.is_none()
        && session.composer.is_empty()
        && session.composer.at_last_line()
        && footer_count(session) > 0
    {
        let count = footer_count(session);
        state.footer.enter(count);
        return Vec::new();
    }

    if state
        .active_session()
        .is_some_and(|session| session.menu.is_some())
        && let Some(effects) = handle_active_menu_key(state, key, action)
    {
        return effects;
    }

    if matches!(action, Some(Action::Submit)) {
        return submit_composer(state);
    }

    if matches!(action, Some(Action::Cancel)) {
        return handle_escape(state);
    }

    if matches!(key, Key::Char('?'))
        && state
            .active_session()
            .is_some_and(|session| session.composer.is_empty() && session.menu.is_none())
    {
        state.overlay = Some(Overlay::Help { scroll: 0 });
        return Vec::new();
    }

    if let Key::Char(character) = key {
        if let Some(session) = state.active_session_mut() {
            session.composer.insert_char(character);
        }
        return sync_inline_menu(state);
    }

    if let Some(session) = state.active_session_mut() {
        apply_editor_action(session, action);
    }
    sync_inline_menu(state)
}

fn handle_ctrl_c(state: &mut AppState) -> Vec<Effect> {
    if state
        .active_session()
        .is_some_and(|session| session.menu.is_some())
    {
        if let Some(session) = state.active_session_mut() {
            session.menu = None;
        }
        return Vec::new();
    }
    let running = state
        .active_session()
        .is_some_and(|session| session.running_turn);
    if running {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        if let StudyPhase::Learning { session: studying } = &state.study
            && studying == &session
        {
            state.study = StudyPhase::Idle;
            state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
        }
        return vec![Effect::Interrupt { session }];
    }
    let has_draft = state
        .active_session()
        .is_some_and(|session| !session.composer.is_empty());
    if has_draft {
        if let Some(session) = state.active_session_mut() {
            session.composer.clear_undoable();
        }
        state.set_toast("draft cleared (ctrl+z to undo)", ToastKind::Info);
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if state
        .last_ctrl_c_ms
        .is_some_and(|prev| now.saturating_sub(prev) <= DOUBLE_CTRL_C_WINDOW_MS)
    {
        state.last_ctrl_c_ms = None;
        return vec![Effect::Quit];
    }
    state.last_ctrl_c_ms = Some(now);
    state.set_toast("press Ctrl+C again to quit", ToastKind::Info);
    Vec::new()
}

fn handle_escape(state: &mut AppState) -> Vec<Effect> {
    if state.drag_selection.take().is_some() || state.screen_selection.take().is_some() {
        return Vec::new();
    }
    let running = state
        .active_session()
        .is_some_and(|session| session.running_turn);
    if running {
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        if let StudyPhase::Learning { session: studying } = &state.study
            && studying == &session
        {
            state.study = StudyPhase::Idle;
            state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
        }
        return vec![Effect::Interrupt { session }];
    }
    let empty_composer = state
        .active_session()
        .is_some_and(|session| session.composer.is_empty());
    if !empty_composer {
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if state
        .last_empty_esc_ms
        .is_some_and(|previous| now.saturating_sub(previous) <= DOUBLE_ESC_WINDOW_MS)
    {
        state.last_empty_esc_ms = None;
        return execute_command(state, "tree", "");
    }
    state.last_empty_esc_ms = Some(now);
    if state
        .active_session()
        .is_some_and(|session| !session.transcript.is_empty())
    {
        state.set_toast(t!("app.esc_rewind_hint"), ToastKind::Info);
    }
    Vec::new()
}

fn handle_active_menu_key(
    state: &mut AppState,
    key: Key,
    action: Option<Action>,
) -> Option<Vec<Effect>> {
    let menu_has_items = state
        .active_session()
        .and_then(|s| s.menu.as_ref())
        .is_some_and(|menu| !menu.selection.is_empty());
    match (key, action) {
        (Key::Esc, _) | (_, Some(Action::Cancel)) => {
            if let Some(session) = state.active_session_mut() {
                session.menu = None;
            }
            Some(Vec::new())
        }
        (Key::Up, _) if menu_has_items => {
            if let Some(menu) = state.active_session_mut().and_then(|s| s.menu.as_mut()) {
                menu.move_up();
            }
            Some(Vec::new())
        }
        (Key::Down, _) if menu_has_items => {
            if let Some(menu) = state.active_session_mut().and_then(|s| s.menu.as_mut()) {
                menu.move_down();
            }
            Some(Vec::new())
        }
        (Key::Tab, _) | (_, Some(Action::Complete)) if menu_has_items => {
            Some(accept_menu_item(state, false))
        }
        (Key::Enter, _) | (_, Some(Action::Submit)) if menu_has_items => {
            Some(accept_menu_item(state, true))
        }
        _ => None,
    }
}

fn accept_menu_item(state: &mut AppState, execute_if_command: bool) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    let Some(menu) = session.menu.take() else {
        return Vec::new();
    };
    let Some(selected) = menu.selection.selected_item().map(str::to_owned) else {
        return Vec::new();
    };
    match menu.kind {
        MenuKind::Commands => {
            let cmd_name = selected
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_owned();
            let wants_args = commands::find(&cmd_name)
                .is_some_and(|cmd| cmd.args == commands::ArgShape::Text);
            if execute_if_command && !wants_args {
                session.composer.clear();
                return execute_command(state, &cmd_name, "");
            }
            session.composer.replace_line_range(
                menu.line_index,
                menu.start_char,
                menu.end_char,
                &format!("/{cmd_name} "),
            );
            Vec::new()
        }
        MenuKind::Files => {
            session.composer.replace_line_range(
                menu.line_index,
                menu.start_char,
                menu.end_char,
                &format!("{selected} "),
            );
            Vec::new()
        }
    }
}

fn sync_inline_menu(state: &mut AppState) -> Vec<Effect> {
    let Some(session_id) = state.tabs.active_id().map(str::to_owned) else {
        return Vec::new();
    };
    let Some(trigger) = state
        .active_session()
        .and_then(|session| detect_trigger(&session.composer))
    else {
        if let Some(session) = state.active_session_mut() {
            session.menu = None;
        }
        return Vec::new();
    };
    match trigger.kind {
        MenuKind::Commands => {
            let has_commands_menu = state.active_session().is_some_and(|session| {
                session
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.kind == MenuKind::Commands)
            });
            if has_commands_menu {
                if let Some(menu) = state
                    .active_session_mut()
                    .and_then(|session| session.menu.as_mut())
                {
                    menu.update_trigger(&trigger);
                }
            } else {
                let items = crate::skills::completion_items(&state.skills);
                if let Some(session) = state.active_session_mut() {
                    session.menu = Some(Menu::commands(items, &trigger));
                }
                return vec![Effect::RefreshSkills];
            }
            Vec::new()
        }
        MenuKind::Files => {
            let prefix = trigger.query.clone();
            let same_menu = state.active_session().is_some_and(|session| {
                session
                    .menu
                    .as_ref()
                    .is_some_and(|menu| {
                        menu.kind == MenuKind::Files
                            && menu.query == prefix
                            && menu
                                .pending_file_request
                                .is_none_or(|id| id == state.file_completion_request_id)
                    })
            });
            if same_menu {
                if let Some(menu) = state
                    .active_session_mut()
                    .and_then(|session| session.menu.as_mut())
                {
                    menu.update_trigger(&trigger);
                }
                return Vec::new();
            }
            state.file_completion_request_id = state.file_completion_request_id.wrapping_add(1);
            let request_id = state.file_completion_request_id;
            if let Some(session) = state.active_session_mut() {
                let mut menu = Menu::files(Vec::new(), &trigger);
                menu.pending_file_request = Some(request_id);
                session.menu = Some(menu);
            }
            vec![Effect::LoadFiles {
                request_id,
                session: session_id,
                prefix,
            }]
        }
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
        Action::DeleteWordForward => editor.delete_word_forward(),
        Action::KillLineBackward => editor.kill_to_start(),
        Action::KillLineForward => editor.kill_to_end(),
        Action::CursorLeft => editor.move_left(),
        Action::CursorRight => editor.move_right(),
        Action::CursorUp => {
            if editor.is_single_line() {
                editor.history_previous();
            } else if !editor.at_first_line() {
                editor.move_up();
            }
        }
        Action::CursorDown => {
            if editor.is_single_line() {
                editor.history_next();
            } else if !editor.at_last_line() {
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

pub fn submit_composer(state: &mut AppState) -> Vec<Effect> {
    let Some(session) = state.active_session_mut() else {
        return Vec::new();
    };
    session.menu = None;
    let raw = session.composer.text();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    if let Some(invocation) = commands::parse(&raw) {
        let typed = raw.trim().to_owned();
        let mut args = invocation.args.clone();
        if commands::find(&invocation.name).is_none() {
            let expanded_raw = session.composer.expanded_text();
            if let Some(expanded) = commands::parse(&expanded_raw)
                && expanded.name == invocation.name
            {
                args = expanded.args;
            }
        }
        session.composer.clear();
        return execute_command_with_typed(state, &invocation.name, &args, Some(&typed));
    }
    if session.read_only {
        session.composer.clear();
        state.set_toast("read-only session: cannot send messages", ToastKind::Warning);
        return Vec::new();
    }
    let text = session.composer.submit();
    queue_user_prompt(state, text.clone(), &text)
}

fn queue_user_prompt(state: &mut AppState, text: String, title_text: &str) -> Vec<Effect> {
    let Some(session) = state.tabs.active_id().map(str::to_owned) else {
        return Vec::new();
    };
    queue_user_prompt_for_session(state, &session, text, title_text)
}

fn queue_user_prompt_for_session(
    state: &mut AppState,
    session: &str,
    text: String,
    title_text: &str,
) -> Vec<Effect> {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return Vec::new();
    };
    let is_first_prompt = session_state.transcript.is_empty();
    session_state.queued += 1;
    session_state.transcript.push_user(text.clone());
    if is_first_prompt {
        let title = make_session_title(title_text);
        state.tabs.set_title(session, &title);
    }
    vec![Effect::Submit {
        session: session.to_owned(),
        text,
    }]
}

pub fn execute_command(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    execute_command_with_typed(state, name, args, None)
}

fn execute_command_with_typed(
    state: &mut AppState,
    name: &str,
    args: &str,
    typed: Option<&str>,
) -> Vec<Effect> {
    let Some(command) = commands::find(name) else {
        return execute_skill_command(state, name, args, typed);
    };
    match command.name {
        "help" => {
            state.overlay = Some(Overlay::Help { scroll: 0 });
            Vec::new()
        }
        "setup" => {
            let has_connected = state.providers.iter().any(|p| p.configured);
            let has_model = state
                .active_session()
                .is_some_and(|s| !s.model.is_empty() && s.model != "no model");
            let mut flow = crate::onboarding::OnboardingFlow::manual(has_connected, has_model);
            let effects = overlay_input::maybe_load_onboarding_step_models(state, &mut flow);
            state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
            effects
        }
        "config" => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route: ConfigRoute::Hub,
            scope: WriteScope::Project,
            onboarding_entry_page: None,
            status_message: None,
        }))],
        "skills" => {
            state.overlay = Some(Overlay::Skills(Box::new(crate::skills::SkillsView::new(
                &state.skills,
            ))));
            vec![Effect::RefreshSkills]
        }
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
            if state
                .active_session()
                .is_some_and(|session| session.running_turn)
            {
                state.set_toast(t!("app.tree_busy"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadTree { session }]
        }
        "plan" => {
            if state
                .active_session()
                .is_some_and(|session| session.read_only)
            {
                state.set_toast(t!("app.plan_read_only"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadPlan { session }]
        }
        "btw" => {
            if args.trim().is_empty() {
                state.set_toast(t!(crate::btw::EMPTY_QUESTION), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            state.overlay = Some(Overlay::Btw(Box::new(crate::btw::BtwOverlay::new(
                args,
                std::sync::Arc::clone(&cancel),
            ))));
            vec![Effect::SideRequest {
                session,
                question: args.to_owned(),
                cancel,
            }]
        }
        "context" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::LoadContext { session }]
        }
        "export" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::ExportTranscript { session }]
        }
        "learn-auto" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            start_study(state, session)
        }
        "compact" => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            let instructions = if args.trim().is_empty() {
                None
            } else {
                Some(args.to_owned())
            };
            vec![Effect::RequestCompaction {
                session,
                instructions,
            }]
        }
        "model" => {
            let trimmed = args.trim();
            let provider_filter = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            let active_model = state
                .active_session()
                .map(|session| session.model.clone())
                .filter(|model| model != "no model" && !model.is_empty());
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let target = ModelPickerTarget::SessionModel {
                continuation: PickerContinuation::Close,
            };
            state.overlay = Some(Overlay::ModelEffort(Box::new(
                crate::models::ModelEffortPicker::loading(
                    crate::models::ModelSlot::Primary,
                    active_model,
                    None,
                    state.thinking,
                    provider_names,
                    WriteScope::Project,
                    crate::models::ModelEffortStage::ChooseModel,
                    PickerContinuation::Close,
                ),
            )));
            vec![Effect::LoadModels {
                target,
                provider_filter,
                scope: WriteScope::Project,
                focus_effort: false,
            }]
        }
        "effort" => {
            let trimmed = args.trim();
            if trimmed.is_empty() {
                let active_model = state
                    .active_session()
                    .map(|session| session.model.clone())
                    .filter(|model| model != "no model" && !model.is_empty());
                let provider_names: Vec<String> =
                    state.providers.iter().map(|p| p.id.clone()).collect();
                let target = ModelPickerTarget::SessionModel {
                    continuation: PickerContinuation::Close,
                };
                state.overlay = Some(Overlay::ModelEffort(Box::new(
                    crate::models::ModelEffortPicker::loading(
                        crate::models::ModelSlot::Primary,
                        active_model,
                        None,
                        state.thinking,
                        provider_names,
                        WriteScope::Project,
                        crate::models::ModelEffortStage::ChooseEffort,
                        PickerContinuation::Close,
                    ),
                )));
                vec![Effect::LoadModels {
                    target,
                    provider_filter: None,
                    scope: WriteScope::Project,
                    focus_effort: true,
                }]
            } else if let Some((label, value)) = crate::models::parse_effort_arg(trimmed) {
                state.set_toast(
                    t!(
                        "models.effort_set",
                        label = label.as_str(),
                        value = value.as_str()
                    ),
                    ToastKind::Success,
                );
                vec![Effect::WriteSetting {
                    key: "thinking".to_owned(),
                    value,
                    scope: WriteScope::Project,
                }]
            } else {
                state.set_toast(t!("models.effort_invalid", value = trimmed), ToastKind::Warning);
                Vec::new()
            }
        }
        "login" => {
            state.overlay = Some(Overlay::Login(crate::login::LoginFlow::new(
                state.providers.clone(),
                false,
            )));
            Vec::new()
        }
        "logout" => {
            state.overlay = Some(Overlay::Login(crate::login::LoginFlow::new(
                state.providers.clone(),
                true,
            )));
            Vec::new()
        }
        "copy" => {
            let text = state
                .active_session()
                .and_then(|session| session.transcript.last_assistant_text())
                .map(str::to_owned);
            match text {
                Some(text) => {
                    let lines = text.lines().count().max(1);
                    state.set_toast(
                        format!("copied last reply ({lines} lines)"),
                        ToastKind::Success,
                    );
                    vec![Effect::Copy { text }]
                }
                None => {
                    state.set_toast(t!("app.nothing_to_copy"), ToastKind::Info);
                    Vec::new()
                }
            }
        }
        "subtask" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadAgents { direct_args }]
        }
        "dynamic-workflow" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadWorkflows { direct_args }]
        }
        "reload" => {
            if state
                .sessions
                .values()
                .any(|session| session.running_turn)
            {
                state.set_toast(t!("app.reload_busy"), ToastKind::Warning);
                return Vec::new();
            }
            vec![Effect::ReloadExtensions]
        }
        "research" => match crate::research::parse_direct_args(args) {
            crate::research::DirectResearchArgs::OpenOverlay(depth) => {
                let mut flow = crate::research::ResearchFlow::with_depth(depth);
                flow.web_tools_available = state.extensions.iter().any(|extension| {
                    extension.tools.iter().any(|tool| {
                        matches!(tool.role, lh_core::ToolRole::WebSearch | lh_core::ToolRole::WebFetch)
                    })
                });
                state.overlay = Some(Overlay::Research(flow));
                Vec::new()
            }
            crate::research::DirectResearchArgs::MissingResumeId => {
                state.set_toast("usage: /research resume <run-id>", ToastKind::Warning);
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
                        state.set_toast(
                            t!("research.invalid_run_id", run_id = raw_id.as_str()),
                            ToastKind::Warning,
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
        },
        _ => Vec::new(),
    }
}

fn unknown_skill_command(state: &mut AppState, name: &str) -> Vec<Effect> {
    state.set_toast(t!("command.unknown", name = name), ToastKind::Warning);
    Vec::new()
}

fn execute_skill_command(
    state: &mut AppState,
    name: &str,
    args: &str,
    typed: Option<&str>,
) -> Vec<Effect> {
    if !crate::skills::slash_available(name) {
        return unknown_skill_command(state, name);
    }
    if state
        .active_session()
        .is_some_and(|session| session.read_only)
    {
        state.set_toast(t!(crate::skills::strings::READ_ONLY), ToastKind::Warning);
        return Vec::new();
    }
    let Some(session) = state.tabs.active_id().map(str::to_owned) else {
        return Vec::new();
    };
    vec![Effect::LoadSkill {
        session,
        name: name.to_owned(),
        args: args.to_owned(),
        typed: typed.map(str::to_owned),
    }]
}

fn finish_skill_command(
    state: &mut AppState,
    session: &str,
    name: &str,
    args: &str,
    typed: Option<&str>,
    skill: Option<lh_core::SkillDocument>,
) -> Vec<Effect> {
    let Some(skill) = skill else {
        return unknown_skill_command(state, name);
    };
    if skill.body.trim().is_empty() {
        state.set_toast(
            t!(crate::skills::strings::EMPTY_BODY, name = name),
            ToastKind::Warning,
        );
        return Vec::new();
    }
    let Some(session_state) = state.sessions.get(session) else {
        return Vec::new();
    };
    if session_state.read_only {
        state.set_toast(t!(crate::skills::strings::READ_ONLY), ToastKind::Warning);
        return Vec::new();
    }
    let compact = typed
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let args = args.trim();
            if args.is_empty() {
                format!("/{name}")
            } else {
                format!("/{name} {args}")
            }
        });
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.composer.record_history(&compact);
    }
    let expanded = crate::skills::expand_skill(&skill, args);
    queue_user_prompt_for_session(state, session, expanded, &compact)
}

fn cycle_mode(state: &mut AppState) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let StudyPhase::Learning { session } = &state.study {
        effects.push(Effect::Interrupt {
            session: session.clone(),
        });
        state.study = StudyPhase::Idle;
        state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
    }
    let current = ApprovalMode::parse(&state.mode).unwrap_or_default();
    let next = modes::next(current, cfg!(feature = "bundled"));
    let Some(session) = state.tabs.active_id().map(str::to_owned) else {
        return effects;
    };
    if next == ApprovalMode::Auto {
        if !state.reviewer_model_configured {
            effects.extend(open_auto_reviewer_picker(state));
            return effects;
        }
        effects.extend(enter_auto_mode(state, session));
        return effects;
    }
    effects.push(write_mode(state, next));
    effects
}

pub(crate) fn enter_auto_mode(state: &mut AppState, session: String) -> Vec<Effect> {
    if state.auto_study == AutoStudy::Never {
        return vec![write_mode(state, ApprovalMode::Auto)];
    }
    state.study = StudyPhase::Checking {
        session: session.clone(),
    };
    vec![Effect::LoadMemoryPresence { session }]
}

fn open_auto_reviewer_picker(state: &mut AppState) -> Vec<Effect> {
    let active_model = state
        .active_session()
        .map(|session| session.model.clone())
        .filter(|model| model != "no model" && !model.is_empty());
    let inherited_summary = active_model.as_ref().map(|m| {
        format!(
            "{} · {}",
            crate::models::short_model_name(m),
            crate::models::effort_label(state.thinking)
        )
    });
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    let target = ModelPickerTarget::AutoModeReviewer;
    let mut picker = crate::models::ModelEffortPicker::loading(
        crate::models::ModelSlot::Reviewer,
        state.reviewer_model.clone().or(active_model),
        inherited_summary,
        state.thinking,
        provider_names,
        WriteScope::Project,
        crate::models::ModelEffortStage::ChooseModel,
        PickerContinuation::EnterAutoMode,
    );
    picker.auto_mode_skip = true;
    state.overlay = Some(Overlay::ModelEffort(Box::new(picker)));
    vec![Effect::LoadModels {
        target,
        provider_filter: None,
        scope: WriteScope::Project,
        focus_effort: false,
    }]
}

pub(crate) fn start_study(state: &mut AppState, session: String) -> Vec<Effect> {
    if !state.reviewer_model_configured {
        return open_auto_reviewer_picker(state);
    }
    if state
        .sessions
        .get(&session)
        .is_some_and(|session| session.running_turn)
    {
        state.set_toast(t!(mode_strings::STUDY_BUSY), ToastKind::Warning);
        return Vec::new();
    }
    state.study = StudyPhase::Learning {
        session: session.clone(),
    };
    let prompt = modes::prompt();
    if let Some(session_state) = state.sessions.get_mut(&session) {
        session_state.transcript.push_user(prompt.clone());
        session_state.queued += 1;
    }
    state.set_toast(t!(mode_strings::STUDY_STARTED), ToastKind::Info);
    vec![Effect::Submit {
        session,
        text: prompt,
    }]
}

pub(crate) fn write_mode(state: &mut AppState, mode: ApprovalMode) -> Effect {
    state.set_toast(
        t!(mode_strings::SWITCHED, mode = mode.as_str()),
        ToastKind::Info,
    );
    Effect::WriteSetting {
        key: "approval.mode".to_owned(),
        value: mode.as_str().to_owned(),
        scope: WriteScope::Project,
    }
}

fn notify(state: &mut AppState, kind: NoticeKind, message: String) -> Vec<Effect> {
    let now = crate::engine::now_ms().0.max(0) as u64;
    let _ = kind;
    if notifications::should_notify(
        state.notifications_enabled,
        state.terminal_focused,
        state.last_notification_ms,
        now,
    ) {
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
            configured: declaration.auth.is_none(),
            auth_is_none: declaration.auth.is_none(),
        })
        .collect();
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}

fn split_first_token(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((first, rest)) => Some((first, rest.trim())),
        None => Some((trimmed, "")),
    }
}

fn make_session_title(text: &str) -> String {
    let display = crate::skills::display_text(text);
    let first_line = display.lines().next().unwrap_or("").trim();
    if first_line.chars().count() <= 32 {
        first_line.to_owned()
    } else {
        let prefix: String = first_line.chars().take(31).collect();
        format!("{prefix}…")
    }
}

fn first_user_title(blocks: &[Block]) -> String {
    blocks
        .iter()
        .find_map(|block| match block {
            Block::User { text } => Some(make_session_title(text)),
            _ => None,
        })
        .unwrap_or_default()
}

fn login_continuation(state: &AppState) -> LoginContinuation {
    match &state.overlay {
        Some(Overlay::Login(flow)) => flow.continuation.clone(),
        _ => LoginContinuation::Close,
    }
}

fn mark_provider_configured(state: &mut AppState, provider: &str) {
    if let Some(choice) = state.providers.iter_mut().find(|c| c.id == provider) {
        choice.configured = true;
    }
}


fn set_onboarding_status_message(state: &mut AppState, message: String, is_error: bool) {
    if let Some(Overlay::Onboarding(flow)) = &mut state.overlay {
        flow.status_message = Some((message, is_error));
    } else if let Some(flow) = &mut state.pending_onboarding {
        flow.status_message = Some((message, is_error));
    }
}

fn apply_login_continuation(
    state: &mut AppState,
    continuation: LoginContinuation,
    status_message: Option<String>,
    effects: &mut Vec<Effect>,
) {
    match continuation {
        LoginContinuation::Close => {}
        LoginContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => {
            effects.push(Effect::LoadConfig(Some(ConfigOpenTarget {
                route,
                scope,
                onboarding_entry_page,
                status_message,
            })));
        }
        LoginContinuation::ReturnToOnboarding => {
            if let Some(mut flow) = state.pending_onboarding.take() {
                if let Some(message) = status_message {
                    flow.status_message = Some((message, false));
                }
                let message = flow.status_message.take().map(|(message, _)| message);
                flow.return_to_hub(1, message);
                effects.extend(overlay_input::maybe_load_onboarding_step_models(
                    state, &mut flow,
                ));
                state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
            }
        }
    }
}
