use lh_core::{ApprovalMode, AutoStudy, WriteScope};
use rust_i18n::t;

use super::{
    composer_input::queue_user_prompt_for_session,
    effect::Effect,
    overlay_input,
    state::{AppState, ConfigOpenTarget, Overlay, ToastKind},
};
use crate::{
    commands,
    config::ConfigRoute,
    models::{ModelPickerTarget, PickerContinuation},
    modes::{self, StudyPhase, strings as mode_strings},
};

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub fn execute_command(state: &mut AppState, name: &str, args: &str) -> Vec<Effect> {
    execute_command_with_typed(state, name, args, None)
}

pub(super) fn execute_command_with_typed(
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
            state.push_overlay(Overlay::Help { scroll: 0 });
            Vec::new()
        }
        "setup" => {
            let has_connected = state.providers.iter().any(|p| p.configured);
            let has_model = state
                .active_session()
                .is_some_and(|s| !s.model.is_empty() && s.model != "no model");
            let mut flow = crate::onboarding::OnboardingFlow::manual(has_connected, has_model);
            let effects = overlay_input::maybe_load_onboarding_step_models(state, &mut flow);
            state.push_overlay(Overlay::Onboarding(Box::new(flow)));
            effects
        }
        "config" => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route: ConfigRoute::Hub,
            scope: WriteScope::Project,
            onboarding_entry_page: None,
            status_message: None,
        }))],
        "skills" => {
            state.push_overlay(Overlay::Skills(Box::new(crate::skills::SkillsView::new(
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
        "fork" => {
            if state
                .active_session()
                .is_some_and(|session| session.running_turn)
            {
                state.set_toast(t!("app.session_copy_busy"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::ForkSession {
                session,
                leaf: None,
            }]
        }
        "clone" => {
            if state
                .active_session()
                .is_some_and(|session| session.running_turn)
            {
                state.set_toast(t!("app.session_copy_busy"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            vec![Effect::CloneSession { session }]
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
            let cancel = tokio_util::sync::CancellationToken::new();
            state.push_overlay(Overlay::Btw(Box::new(crate::btw::BtwOverlay::new(
                args,
                cancel.clone(),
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
            state.push_overlay(Overlay::ModelEffort(Box::new(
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
                state.push_overlay(Overlay::ModelEffort(Box::new(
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
                state.set_toast(
                    t!("models.effort_invalid", value = trimmed),
                    ToastKind::Warning,
                );
                Vec::new()
            }
        }
        "login" => {
            state.push_overlay(Overlay::Login(crate::login::LoginFlow::new(
                state.providers.clone(),
                false,
            )));
            Vec::new()
        }
        "logout" => {
            state.push_overlay(Overlay::Login(crate::login::LoginFlow::new(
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
            vec![Effect::LoadDynamicWorkflows { direct_args }]
        }
        "reload" => {
            if state.sessions.values().any(|session| session.running_turn) {
                state.set_toast(t!("app.reload_busy"), ToastKind::Warning);
                return Vec::new();
            }
            vec![Effect::ReloadExtensions]
        }
        "deep-research" => match crate::deep_research::parse_direct_args(args) {
            crate::deep_research::DirectDeepResearchArgs::OpenOverlay(depth) => {
                let mut flow = crate::deep_research::DeepResearchFlow::with_depth(depth);
                flow.web_tools_available = state.extensions.iter().any(|extension| {
                    extension.tools.iter().any(|tool| {
                        matches!(
                            tool.role,
                            lh_core::ToolRole::WebSearch | lh_core::ToolRole::WebFetch
                        )
                    })
                });
                state.push_overlay(Overlay::DeepResearch(flow));
                Vec::new()
            }
            crate::deep_research::DirectDeepResearchArgs::MissingResumeId => {
                state.set_toast("usage: /deep-research resume <run-id>", ToastKind::Warning);
                Vec::new()
            }
            crate::deep_research::DirectDeepResearchArgs::Resume(raw_id) => {
                match lh_core::DeepResearchRunId::new(raw_id.clone()) {
                    Ok(run_id) => {
                        let session = state.tabs.active_id().unwrap_or("").to_owned();
                        vec![Effect::RunDeepResearch {
                            session,
                            launch: Box::new(lh_core::DeepResearchLaunch {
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
                            t!("deep_research.invalid_run_id", run_id = raw_id.as_str()),
                            ToastKind::Warning,
                        );
                        Vec::new()
                    }
                }
            }
            crate::deep_research::DirectDeepResearchArgs::Launch { depth, question } => {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                let context_brief = state
                    .active_session()
                    .and_then(|s| s.transcript.last_assistant_text())
                    .map(str::to_owned);
                vec![Effect::RunDeepResearch {
                    session,
                    launch: Box::new(lh_core::DeepResearchLaunch {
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

pub(super) fn finish_skill_command(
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

pub(super) fn cycle_mode(state: &mut AppState) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let StudyPhase::Learning { session } = &state.study {
        effects.push(Effect::Interrupt {
            session: session.clone(),
        });
        state.study = StudyPhase::Idle;
        state.set_toast(t!(mode_strings::STUDY_CANCELED), ToastKind::Warning);
    }
    let current = ApprovalMode::parse(&state.mode).unwrap_or_default();
    let next = modes::next(current, is_bundled_variant());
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
    state.push_overlay(Overlay::ModelEffort(Box::new(picker)));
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

pub(super) fn split_first_token(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((first, rest)) => Some((first, rest.trim())),
        None => Some((trimmed, "")),
    }
}
