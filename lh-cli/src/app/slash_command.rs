use crate::ui::TextScroll;
use lh_core::api::config::WriteScope;
use lh_core::api::tools::ApprovalMode;
use rust_i18n::t;

use super::{
    composer_input::queue_user_prompt_for_session,
    effect::Effect,
    overlay_input::{open_reviewer_model, open_session_model},
    state::{AppState, ConfigOpenTarget, Overlay, ToastKind},
};
use crate::{
    commands,
    config::ConfigRoute,
    goal::GoalCommand,
    login::{LoginContinuation, LoginFlow},
    models::ModelEffortStage,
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

const WRITING_COMMANDS: [&str; 8] = [
    "tree",
    "plan",
    "goal",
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
            state.push_overlay(Overlay::Help {
                scroll: TextScroll::default(),
            });
            Vec::new()
        }
        "config" => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route: ConfigRoute::Hub,
            scope: WriteScope::Project,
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
        "tree" | "fork" | "plan" | "goal" | "btw" | "context" | "export" | "compact" => {
            execute_session_command(state, command.name, args)
        }
        "model" => open_session_model(state, args, ModelEffortStage::ChooseModel),
        "effort" => command_effort(state, args),
        "login" | "logout" => {
            let providers = state.providers.clone();
            let mut flow = if command.name == "logout" {
                LoginFlow::log_out(providers)
            } else {
                LoginFlow::log_in(providers, LoginContinuation::Close)
            };
            flow.list.search_for(args.trim());
            state.push_overlay(Overlay::Login(flow));
            Vec::new()
        }
        "copy" => command_copy(state),
        "subtask" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadAgents { direct_args }]
        }
        "dynamic-workflow" => {
            let direct_args = (!args.trim().is_empty()).then(|| args.trim().to_owned());
            vec![Effect::LoadDynamicWorkflows {
                session: state.active_id.clone(),
                direct_args,
            }]
        }
        "profile" => command_profile(state, args),
        "reload" => vec![Effect::ReloadExtensions],
        _ => Vec::new(),
    }
}

pub(super) fn refuse_command(state: &mut AppState, session: &str, name: &str, reason: &str) {
    if let Some(session) = state.sessions.get_mut(session) {
        session.give_back_command(name);
    }
    state.set_toast(reason, ToastKind::Warning);
}

pub(super) fn fail_command(state: &mut AppState, session: &str, name: &str, reason: &str) {
    refuse_command(state, session, name, reason);
    state.set_toast(reason, ToastKind::Error);
}

fn refuse_read_only(state: &mut AppState, session: &str, command: &str) -> bool {
    let is_read_only = state
        .sessions
        .get(session)
        .is_some_and(|session| session.read_only);
    if is_read_only {
        let reason = t!("app.read_only_command", command = command);
        refuse_command(state, session, command, &reason);
    }
    is_read_only
}

fn execute_session_command(state: &mut AppState, command: &str, args: &str) -> Vec<Effect> {
    let session = state.active_id.clone();
    match command {
        "tree" => vec![Effect::LoadTree { session }],
        "fork" => vec![Effect::ForkSession { session }],
        "plan" => vec![Effect::LoadPlan { session }],
        "goal" => run_goal_command(state, session, args),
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

fn run_goal_command(state: &mut AppState, session: String, args: &str) -> Vec<Effect> {
    if let GoalCommand::Start { objective } = GoalCommand::parse(args)
        && let Some(session_state) = state.sessions.get_mut(&session)
        && session_state.title.is_empty()
    {
        session_state.title = crate::sessions::title_line(&objective);
    }
    vec![Effect::RunGoalCommand {
        session,
        args: args.to_owned(),
    }]
}

fn command_effort(state: &mut AppState, args: &str) -> Vec<Effect> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return open_session_model(state, "", ModelEffortStage::ChooseEffort);
    }
    if let Some((label, value)) = crate::models::parse_effort(trimmed) {
        state.set_toast(
            t!(
                "models.effort_set",
                label = label.as_str(),
                value = value.as_str()
            ),
            ToastKind::Success,
        );
        vec![Effect::WriteConfig {
            entries: vec![("thinking".to_owned(), value)],
            scope: WriteScope::Project,
        }]
    } else {
        let session = state.active_id.clone();
        let reason = t!("models.effort_invalid", value = trimmed);
        refuse_command(state, &session, "effort", &reason);
        Vec::new()
    }
}

fn command_profile(state: &mut AppState, args: &str) -> Vec<Effect> {
    match crate::cpu_profile::parse_seconds(args) {
        Ok(duration) => vec![Effect::RecordCpuProfile { duration }],
        Err(reason) => {
            let session = state.active_id.clone();
            refuse_command(state, &session, "profile", &reason);
            Vec::new()
        }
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

fn unknown_skill_command(
    state: &mut AppState,
    session: &str,
    name: &str,
    typed: Option<&str>,
) -> Vec<Effect> {
    if let Some(text) = typed.filter(|_| name.contains('.')) {
        return queue_user_prompt_for_session(state, session, text.into(), text);
    }
    refuse_command(state, session, name, &commands::unknown_command(name));
    Vec::new()
}

fn execute_skill_command(
    state: &mut AppState,
    name: &str,
    args: &str,
    typed: Option<&str>,
) -> Vec<Effect> {
    let session = state.active_id.clone();
    if !crate::skills::slash_available(name) {
        return unknown_skill_command(state, &session, name, typed);
    }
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
        return unknown_skill_command(state, session, name, typed);
    };
    if skill.body.trim().is_empty() {
        let reason = t!(crate::skills::strings::EMPTY_BODY, name = name);
        refuse_command(state, session, name, &reason);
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
    let expanded = crate::skills::expand_skill(&skill, args);
    queue_user_prompt_for_session(state, session, expanded.into(), &compact)
}

pub(super) fn cycle_mode(state: &mut AppState) -> Vec<Effect> {
    let current = ApprovalMode::parse(&state.mode).unwrap_or_default();
    let next = modes::next(current, is_bundled_variant());
    if next == ApprovalMode::Auto && !state.reviewer_model_configured {
        return open_reviewer_model(state);
    }
    vec![write_mode(state, next)]
}

pub(crate) fn write_mode(state: &mut AppState, mode: ApprovalMode) -> Effect {
    state.set_toast(t!("modes.switched", mode = mode.as_str()), ToastKind::Info);
    Effect::WriteConfig {
        entries: vec![("approval.mode".to_owned(), mode.as_str().to_owned())],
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
