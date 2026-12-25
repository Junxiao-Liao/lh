use lh_core::api::config::WriteScope;
use lh_core::api::tools::ApprovalMode;
use rust_i18n::t;

use super::{
    composer_input::queue_user_prompt_for_session,
    effect::Effect,
    running_work::RunningWork,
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

const WRITING_COMMANDS: [&str; 7] = [
    "tree",
    "plan",
    "btw",
    "context",
    "compact",
    "subtask",
    "dynamic-workflow",
];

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
    let session = state.active_id.clone();
    if WRITING_COMMANDS.contains(&command.name) && refuse_read_only(state, &session, command.name) {
        return Vec::new();
    }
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
        "tree" | "fork" | "plan" | "btw" | "context" | "export" | "compact" => {
            execute_session_command(state, command.name, args)
        }
        "model" => open_model_picker(state, args, false),
        "effort" => command_effort(state, args),
        "login" | "logout" => {
            state.push_overlay(Overlay::Login(crate::login::LoginFlow::new(
                state.providers.clone(),
                command.name == "logout",
            )));
            Vec::new()
        }
        "copy" => command_copy(state),
        "subtask" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadAgents { direct_args }]
        }
        "dynamic-workflow" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadDynamicWorkflows { direct_args }]
        }
        "reload" => vec![Effect::ReloadExtensions],
        "deep-research" => command_deep_research(state, args),
        _ => Vec::new(),
    }
}

fn refuse_read_only(state: &mut AppState, session: &str, command: &str) -> bool {
    let is_read_only = state
        .sessions
        .get(session)
        .is_some_and(|session| session.read_only);
    if is_read_only {
        state.set_toast(
            t!("app.read_only_command", command = command),
            ToastKind::Warning,
        );
    }
    is_read_only
}

fn execute_session_command(state: &mut AppState, command: &str, args: &str) -> Vec<Effect> {
    let session = state.active_id.clone();
    match command {
        "tree" => {
            if state
                .active_session()
                .is_some_and(|session| session.running_turn)
            {
                state.set_toast(t!("app.tree_busy"), ToastKind::Warning);
                return Vec::new();
            }
            vec![Effect::LoadTree { session }]
        }
        "fork" => {
            let refusal = match state.running_work() {
                None => return vec![Effect::ForkSession { session }],
                Some(RunningWork::Turn) => t!("app.session_copy_busy"),
                Some(RunningWork::Tasks) => t!("app.session_copy_tasks"),
            };
            state.set_toast(refusal, ToastKind::Warning);
            Vec::new()
        }
        "plan" => vec![Effect::LoadPlan { session }],
        "btw" => {
            if args.trim().is_empty() {
                state.set_toast(t!(crate::btw::EMPTY_QUESTION), ToastKind::Warning);
                return Vec::new();
            }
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
        "context" => vec![Effect::LoadContext { session }],
        "export" => {
            let trimmed = args.trim();
            let path = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            vec![Effect::ExportTranscript { session, path }]
        }
        "compact" => {
            let instructions = (!args.trim().is_empty()).then(|| args.to_owned());
            vec![Effect::RequestCompaction {
                session,
                instructions,
            }]
        }
        _ => Vec::new(),
    }
}

fn open_model_picker(state: &mut AppState, args: &str, focus_effort: bool) -> Vec<Effect> {
    let trimmed = args.trim();
    let provider_filter = (!focus_effort && !trimmed.is_empty()).then(|| trimmed.to_owned());
    let active_model = state
        .active_session()
        .map(|session| session.model.clone())
        .filter(|model| model != rust_i18n::t!("app.no_model").as_ref() && !model.is_empty());
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    let target = ModelPickerTarget::SessionModel {
        continuation: PickerContinuation::Close,
    };
    let stage = if focus_effort {
        crate::models::ModelEffortStage::ChooseEffort
    } else {
        crate::models::ModelEffortStage::ChooseModel
    };
    state.push_overlay(Overlay::ModelEffort(Box::new(
        crate::models::ModelEffortPicker::loading(crate::models::ModelPickerInit {
            slot: crate::models::ModelSlot::Primary,
            active_model,
            inherited_summary: None,
            initial_effort: state.thinking,
            providers: provider_names,
            scope: WriteScope::Project,
            stage,
            continuation: PickerContinuation::Close,
        }),
    )));
    vec![Effect::LoadModels {
        target,
        provider_filter,
        scope: WriteScope::Project,
        focus_effort,
    }]
}

fn command_effort(state: &mut AppState, args: &str) -> Vec<Effect> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return open_model_picker(state, "", true);
    }
    if let Some((label, value)) = crate::models::parse_effort_arg(trimmed) {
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

fn command_copy(state: &mut AppState) -> Vec<Effect> {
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

fn command_deep_research(state: &mut AppState, args: &str) -> Vec<Effect> {
    match crate::deep_research::parse_direct_args(args) {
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
    let session = state.active_id.clone();
    if refuse_read_only(state, &session, name) {
        return Vec::new();
    }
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
    if refuse_read_only(state, session, name) {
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
