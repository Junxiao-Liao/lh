use lh_core::api::config::WriteScope;
use lh_core::api::tools::ApprovalMode;
use rust_i18n::t;

use super::{
    composer_input::queue_user_prompt_for_session,
    effect::Effect,
    state::{AppState, ConfigOpenTarget, Overlay, ToastKind},
};
use crate::{
    commands,
    config::ConfigRoute,
    models::{ModelPickerTarget, PickerContinuation},
    modes::{self},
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
            let session = state.active_id.clone();
            vec![Effect::LoadTree { session }]
        }
        "fork" => {
            if state.switching_busy() {
                state.set_toast(t!("app.session_copy_busy"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.active_id.clone();
            vec![Effect::ForkSession { session }]
        }
        "plan" => {
            if state
                .active_session()
                .is_some_and(|session| session.read_only)
            {
                state.set_toast(t!("app.plan_read_only"), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.active_id.clone();
            vec![Effect::LoadPlan { session }]
        }
        "btw" => {
            if args.trim().is_empty() {
                state.set_toast(t!(crate::btw::EMPTY_QUESTION), ToastKind::Warning);
                return Vec::new();
            }
            let session = state.active_id.clone();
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
            let session = state.active_id.clone();
            vec![Effect::LoadContext { session }]
        }
        "export" => {
            let session = state.active_id.clone();
            let trimmed = args.trim();
            let path = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            vec![Effect::ExportTranscript { session, path }]
        }
        "compact" => {
            let session = state.active_id.clone();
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
                .filter(|model| {
                    model != rust_i18n::t!("app.no_model").as_ref() && !model.is_empty()
                });
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let target = ModelPickerTarget::SessionModel {
                continuation: PickerContinuation::Close,
            };
            state.push_overlay(Overlay::ModelEffort(Box::new(
                crate::models::ModelEffortPicker::loading(crate::models::ModelPickerInit {
                    slot: crate::models::ModelSlot::Primary,
                    active_model,
                    inherited_summary: None,
                    initial_effort: state.thinking,
                    providers: provider_names,
                    scope: WriteScope::Project,
                    stage: crate::models::ModelEffortStage::ChooseModel,
                    continuation: PickerContinuation::Close,
                }),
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
                    .filter(|model| {
                        model != rust_i18n::t!("app.no_model").as_ref() && !model.is_empty()
                    });
                let provider_names: Vec<String> =
                    state.providers.iter().map(|p| p.id.clone()).collect();
                let target = ModelPickerTarget::SessionModel {
                    continuation: PickerContinuation::Close,
                };
                state.push_overlay(Overlay::ModelEffort(Box::new(
                    crate::models::ModelEffortPicker::loading(crate::models::ModelPickerInit {
                        slot: crate::models::ModelSlot::Primary,
                        active_model,
                        inherited_summary: None,
                        initial_effort: state.thinking,
                        providers: provider_names,
                        scope: WriteScope::Project,
                        stage: crate::models::ModelEffortStage::ChooseEffort,
                        continuation: PickerContinuation::Close,
                    }),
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
                        t!("app.copied_reply", lines = lines).to_string(),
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
                            lh_core::api::tools::ToolRole::WebSearch
                                | lh_core::api::tools::ToolRole::WebFetch
                        )
                    })
                });
                state.push_overlay(Overlay::DeepResearch(flow));
                Vec::new()
            }
            crate::deep_research::DirectDeepResearchArgs::MissingResumeId => {
                state.set_toast(
                    t!(
                        "command.usage",
                        name = "deep-research",
                        args = "resume <run-id>"
                    )
                    .to_string(),
                    ToastKind::Warning,
                );
                Vec::new()
            }
            crate::deep_research::DirectDeepResearchArgs::Resume(raw_id) => {
                match lh_core::api::deep_research::DeepResearchRunId::new(raw_id.clone()) {
                    Ok(run_id) => {
                        let session = state.active_id.clone();
                        vec![Effect::RunDeepResearch {
                            session,
                            launch: Box::new(lh_core::api::deep_research::DeepResearchLaunch {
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
                let session = state.active_id.clone();
                let context_brief = state
                    .active_session()
                    .and_then(|s| s.transcript.last_assistant_text())
                    .map(str::to_owned);
                vec![Effect::RunDeepResearch {
                    session,
                    launch: Box::new(lh_core::api::deep_research::DeepResearchLaunch {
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
    let session = state.active_id.clone();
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
    skill: Option<lh_core::api::skills::SkillDocument>,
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
        .map_or_else(
            || {
                let args = args.trim();
                if args.is_empty() {
                    format!("/{name}")
                } else {
                    format!("/{name} {args}")
                }
            },
            str::to_owned,
        );
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.composer.record_history(&compact);
    }
    let expanded = crate::skills::expand_skill(&skill, args);
    queue_user_prompt_for_session(state, session, expanded, &compact)
}

pub(super) fn cycle_mode(state: &mut AppState) -> Vec<Effect> {
    let current = ApprovalMode::parse(&state.mode).unwrap_or_default();
    let next = modes::next(current, is_bundled_variant());
    if next == ApprovalMode::Auto && !state.reviewer_model_configured {
        return open_auto_reviewer_picker(state);
    }
    vec![write_mode(state, next)]
}

fn open_auto_reviewer_picker(state: &mut AppState) -> Vec<Effect> {
    let active_model = state
        .active_session()
        .map(|session| session.model.clone())
        .filter(|model| model != rust_i18n::t!("app.no_model").as_ref() && !model.is_empty());
    let inherited_summary = active_model.as_ref().map(|m| {
        format!(
            "{} · {}",
            crate::models::short_model_name(m),
            crate::models::effort_label(state.thinking)
        )
    });
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    let target = ModelPickerTarget::AutoModeReviewer;
    let mut picker = crate::models::ModelEffortPicker::loading(crate::models::ModelPickerInit {
        slot: crate::models::ModelSlot::Reviewer,
        active_model: state.reviewer_model.clone().or(active_model),
        inherited_summary,
        initial_effort: state.thinking,
        providers: provider_names,
        scope: WriteScope::Project,
        stage: crate::models::ModelEffortStage::ChooseModel,
        continuation: PickerContinuation::EnterAutoMode,
    });
    picker.enable_auto_mode_skip();
    state.push_overlay(Overlay::ModelEffort(Box::new(picker)));
    vec![Effect::LoadModels {
        target,
        provider_filter: None,
        scope: WriteScope::Project,
        focus_effort: false,
    }]
}

pub(crate) fn write_mode(state: &mut AppState, mode: ApprovalMode) -> Effect {
    state.set_toast(t!("modes.switched", mode = mode.as_str()), ToastKind::Info);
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
