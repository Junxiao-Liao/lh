use lh_core::ApprovalMode;
use rust_i18n::t;

use super::{
    composer_input::make_session_title,
    effect::Effect,
    overlay_input,
    session_event::apply_session_event,
    session_open::populate_transcript,
    slash_command::{finish_skill_command, split_first_token, write_mode},
    state::{
        AppState, ConfigOpenTarget, EngineMessage, Overlay, SessionState, ToastKind, TurnOutcome,
    },
};
use crate::{
    composer::{Menu, MenuKind, detect_trigger},
    config::{ConfigPageId, ConfigRoute},
    login::{LoginContinuation, ProviderChoice},
    models::{ModelPickerTarget, PickerContinuation},
    modes::{self, StudyPhase, strings as mode_strings},
    notifications::{self, NoticeKind},
    selection::Selection,
    transcript::Block,
};

pub(super) fn handle_engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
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
                session_state.sandbox_summary = sandbox_summary;
                session_state.transcript.clear_streaming();
                match &outcome {
                    TurnOutcome::Failed(error) => {
                        session_state.transcript.push_local_system(error.clone());
                    }
                    TurnOutcome::Interrupted => {
                        session_state
                            .transcript
                            .push_local_system(t!("app.interrupted").to_string());
                        session_state.children.clear();
                        if state
                            .tabs
                            .active_id()
                            .is_some_and(|active| active == session.as_str())
                        {
                            state.footer.clamp(session_state.tasks.len());
                            if state
                                .toast
                                .as_ref()
                                .is_some_and(|toast| toast.expires_at_ms.is_none())
                            {
                                state.toast = None;
                            }
                        }
                    }
                    TurnOutcome::Completed(_) => {}
                }
            }
            super::overlay_prompt::prune_closed_interactions(state);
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
            if answer.is_closed() {
                return Vec::new();
            }
            let view = crate::approval::ApprovalView::new(&request, &state.workspace_root);
            if matches!(state.active_overlay(), Some(Overlay::Approval { .. })) {
                state.pending_approvals.push_back((view, answer));
            } else {
                let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
                state.push_overlay(Overlay::Approval {
                    view,
                    answer,
                    scroll: 0,
                    opened_at_ms,
                });
            }
            notify(
                state,
                NoticeKind::ActionRequired,
                t!("notifications.action_required").to_string(),
            )
        }
        EngineMessage::Question { prompt, answer } => {
            if answer.is_closed() {
                return Vec::new();
            }
            let view = crate::question::QuestionView::new(&prompt);
            if matches!(state.active_overlay(), Some(Overlay::Question { .. })) {
                state.pending_questions.push_back((view, answer));
            } else {
                let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
                state.push_overlay(Overlay::Question {
                    view: Box::new(view),
                    answer,
                    opened_at_ms,
                });
            }
            notify(
                state,
                NoticeKind::ActionRequired,
                t!("notifications.action_required").to_string(),
            )
        }
        EngineMessage::SessionsLoaded(listings) => {
            state.push_overlay(Overlay::SessionPicker(crate::sessions::SessionPicker::new(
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
                    agent: found.name.clone(),
                    task: task.to_owned(),
                }];
            }
            state.push_overlay(Overlay::Subtask(crate::subtask::SubtaskFlow::new(agents)));
            Vec::new()
        }
        EngineMessage::DynamicWorkflowsLoaded { files, direct_args } => {
            if let Some(args) = direct_args
                && let Some((dynamic_workflow_name, rest)) = split_first_token(&args)
                && let Some(found) = files
                    .iter()
                    .find(|file| file.name.eq_ignore_ascii_case(dynamic_workflow_name))
            {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                return vec![Effect::RunDynamicWorkflow {
                    session,
                    name: found.name.clone(),
                    path: found.path.clone(),
                    origin: found.origin,
                    arguments: rest.to_owned(),
                }];
            }
            state.push_overlay(Overlay::DynamicWorkflow(
                crate::dynamic_workflows::DynamicWorkflowFlow::new(files),
            ));
            Vec::new()
        }
        EngineMessage::SkillsLoaded(catalog) => {
            state.skills = catalog;
            if let Some(Overlay::Skills(view)) = state.overlay_stack.last_mut() {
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
            super::overlay_prompt::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
            }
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
        EngineMessage::DynamicWorkflowFinished { session, result } => {
            super::overlay_prompt::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
                match result {
                    Ok(outcome) => {
                        session_state.transcript.push_local_system(
                            t!(
                                "app.dynamic_workflow_result",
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
        EngineMessage::DeepResearchFinished { session, result } => {
            super::overlay_prompt::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
                match result {
                    Ok(outcome) => {
                        let outcome = *outcome;
                        session_state.transcript.push_local_system(
                            t!(
                                "app.deep_research_result",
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
            rewound_to_start,
            model,
        } => {
            let title = first_user_title(&blocks);
            let session_state = state
                .sessions
                .entry(session.clone())
                .or_insert_with(|| SessionState::new(&session, &model));
            session_state.read_only = true;
            session_state.model = model;
            populate_transcript(
                &mut session_state.transcript,
                blocks,
                rewound_to_start,
                Vec::new(),
            );
            state.tabs.open(&session, &title);
            state.clear_overlays();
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
            state.push_overlay(Overlay::Trust {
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
        EngineMessage::ExportFinished(result) => {
            match result {
                Ok(path) => state.set_toast(
                    t!("app.exported", path = path.display().to_string()),
                    ToastKind::Success,
                ),
                Err(error) => state.set_toast(
                    t!("app.export_failed", detail = error.as_str()),
                    ToastKind::Error,
                ),
            }
            Vec::new()
        }
        EngineMessage::ModelsLoaded {
            target,
            scope,
            focus_effort,
            catalog,
        } => {
            let slot = target.slot();
            let active_model = match state.active_overlay() {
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
            let (existing_filter, existing_scope) = match state.active_overlay() {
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
            if matches!(state.active_overlay(), Some(Overlay::ModelEffort(_))) {
                state.replace_overlay(Overlay::ModelEffort(Box::new(picker)));
            } else {
                state.push_overlay(Overlay::ModelEffort(Box::new(picker)));
            }
            Vec::new()
        }
        EngineMessage::ConfigModelSlotLoaded {
            slot,
            scope,
            catalog,
        } => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut()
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
            if let Some(flow) = state.find_onboarding_mut() {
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
                if matches!(state.active_overlay(), Some(Overlay::Config(_))) {
                    state.replace_overlay(Overlay::Config(Box::new(surface)));
                } else {
                    state.push_overlay(Overlay::Config(Box::new(surface)));
                }
            } else if let Some(Overlay::Config(existing)) = state.active_overlay_mut() {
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
                if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
                    flow.status_message = Some((
                        format!("Saved custom provider '{provider}' to {saved_path}"),
                        false,
                    ));
                    flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
                } else {
                    state.pop_overlay();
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
                if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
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
            if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
                flow.status_message = Some((message.clone(), !success));
                flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
            } else if success {
                state.set_toast(message, ToastKind::Success);
            } else {
                state.set_toast(message, ToastKind::Error);
            }
            success
                .then_some(Effect::ReloadExtensions)
                .into_iter()
                .collect()
        }
        EngineMessage::SubscriptionUrl { provider, url } => {
            match url {
                Ok(url) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                        flow.show_subscription(&provider, &url);
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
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
                    let notice = t!("login.signed_in", provider = provider.as_str()).to_string();
                    match continuation {
                        LoginContinuation::Close => {
                            if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                                flow.message = Some(notice);
                                flow.message_is_error = false;
                            }
                        }
                        other => {
                            state.pop_overlay();
                            apply_login_continuation(state, other, Some(notice), &mut effects);
                        }
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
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
                    state.pop_overlay();
                    let notice = t!("login.stored", provider = provider.as_str()).to_string();
                    state.set_toast(notice.clone(), ToastKind::Success);
                    effects.push(Effect::RefreshProviders);
                    apply_login_continuation(state, continuation, Some(notice), &mut effects);
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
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
                    state.pop_overlay();
                    state.set_toast(
                        t!("login.removed", provider = provider.as_str()),
                        ToastKind::Success,
                    );
                    effects.push(Effect::RefreshProviders);
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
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
                    if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                        surface.message = Some(message.clone());
                        surface.message_is_error = false;
                    }
                    set_onboarding_status_message(state, message, false);
                }
                Err(error) => {
                    let message = t!("config.write_failed", detail = error.as_str()).to_string();
                    if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                        surface.message = Some(message.clone());
                        surface.message_is_error = true;
                    } else {
                        state.set_toast(message.clone(), ToastKind::Error);
                    }
                    set_onboarding_status_message(state, message, true);
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        EngineMessage::GrantRevoked(result) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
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
        EngineMessage::TreeLoaded {
            entries,
            active_leaf,
            ..
        } => {
            if entries.is_empty() {
                state.set_toast("no conversation turns to rewind", ToastKind::Info);
                return Vec::new();
            }
            state.push_overlay(Overlay::Tree(Box::new(crate::tree::TreeState::new(
                &entries,
                active_leaf,
            ))));
            Vec::new()
        }
        EngineMessage::Rewound {
            session,
            prefill,
            result,
        } => {
            match result {
                Ok(rewound) => {
                    let title = first_user_title(&rewound.blocks);
                    if let Some(session_state) = state.sessions.get_mut(&session) {
                        populate_transcript(
                            &mut session_state.transcript,
                            rewound.blocks,
                            rewound.rewound_to_start,
                            rewound.plan,
                        );
                        if let Some(text) = prefill {
                            session_state.composer.set_text(&text);
                        }
                        session_state.ctx_used = None;
                        session_state.last_cache_hit = None;
                        session_state.has_request = false;
                    }
                    if state.tabs.active_id() == Some(session.as_str()) {
                        state.drag_selection = None;
                        state.screen_selection = None;
                    }
                    state.tabs.set_title(&session, &title);
                    state.set_toast(t!("app.rewound"), ToastKind::Success);
                }
                Err(error) => {
                    state.set_toast(error, ToastKind::Error);
                }
            }
            Vec::new()
        }
        EngineMessage::PlanLoaded { entries, .. } => {
            state.push_overlay(Overlay::Plan(Box::new(crate::plans::PlanEditor::new(
                entries,
            ))));
            Vec::new()
        }
        EngineMessage::PlanWritten(result) => {
            if result.is_ok()
                && let Some(Overlay::Plan(editor)) = state.active_overlay_mut()
            {
                editor.message = Some(t!("app.plan_saved").to_string());
                editor.message_is_error = false;
            }
            if let Err(error) = result {
                if let Some(Overlay::Plan(editor)) = state.active_overlay_mut() {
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
                && let Some(Overlay::Btw(overlay)) = state.active_overlay_mut()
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
                && let Some(Overlay::Btw(overlay)) = state.active_overlay_mut()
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
                    state.push_overlay(Overlay::Context {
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
                        state.push_overlay(Overlay::TaskOutput { task, scroll: 0 });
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
                    state.push_overlay(Overlay::StudyOffer(modes::StudyOffer::new(session)));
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
            }) && trigger
                .as_ref()
                .is_some_and(|trigger| trigger.kind == MenuKind::Files && trigger.query == prefix);
            if valid && let Some(trigger) = trigger {
                session_state.menu = Some(Menu::files(files, &trigger));
            }
            Vec::new()
        }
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
    match state.active_overlay() {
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
    if let Some(flow) = state.find_onboarding_mut() {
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
            if let Some(Overlay::Onboarding(mut flow)) = state.pop_overlay() {
                if let Some(message) = status_message {
                    flow.status_message = Some((message, false));
                }
                let message = flow.status_message.take().map(|(message, _)| message);
                flow.return_to_hub(1, message);
                effects.extend(overlay_input::maybe_load_onboarding_step_models(
                    state, &mut flow,
                ));
                state.push_overlay(Overlay::Onboarding(flow));
            }
        }
    }
}
