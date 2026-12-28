use agent_client_protocol::{v1, v2};

use lh_core::api::session::NativeDelegation;

use super::announced_providers::{
    OWN_PROVIDERS_META, PROVIDERS_META, announced_providers, how_to_add_providers,
};
use super::announced_web_services::{WEB_SERVICES_META, announced_web_services};
use super::commands::available_commands;
use super::runtime::NATIVE_DELEGATION_META;

pub(super) const OPTION_ALLOW_ONCE: &str = "allow_once";
pub(super) const OPTION_ALLOW_SESSION: &str = "allow_session";
pub(super) const OPTION_ALLOW_PROJECT: &str = "allow_project";
pub(super) const OPTION_REJECT_ONCE: &str = "reject_once";

pub(super) const AUTH_METHOD_TERMINAL_LOGIN: &str = "login";

pub(super) const CONFIG_MODE_ID: &str = "mode";
pub(super) const CONFIG_MODEL_ID: &str = "model";
pub(super) const CONFIG_THOUGHT_LEVEL_ID: &str = "thought_level";
pub(super) const SESSION_PLAN_ID: &str = "session-plan";

fn supported_extensions() -> serde_json::Map<String, serde_json::Value> {
    ["acpc/midTurnInput", NATIVE_DELEGATION_META]
        .into_iter()
        .map(|name| (name.to_owned(), serde_json::Value::Bool(true)))
        .chain([
            (PROVIDERS_META.to_owned(), announced_providers()),
            (OWN_PROVIDERS_META.to_owned(), how_to_add_providers()),
            (WEB_SERVICES_META.to_owned(), announced_web_services()),
        ])
        .collect()
}

pub(super) fn v1_agent_info() -> v1::schema::Implementation {
    v1::schema::Implementation::new("lh", crate::update::current_version()).title("lh")
}

pub(super) fn v2_agent_info() -> v2::schema::Implementation {
    v2::schema::Implementation::new("lh", crate::update::current_version()).title("lh")
}

pub(super) fn v1_agent_capabilities() -> v1::schema::AgentCapabilities {
    let session = v1::schema::SessionCapabilities::new()
        .list(v1::schema::SessionListCapabilities::new())
        .resume(v1::schema::SessionResumeCapabilities::new())
        .close(v1::schema::SessionCloseCapabilities::new())
        .system_prompt(v1::schema::SessionSystemPromptCapabilities::new())
        .fork(v1::schema::SessionForkCapabilities::new());
    v1::schema::AgentCapabilities::new()
        .load_session(true)
        .session_capabilities(session)
        .meta(supported_extensions())
}

pub(super) fn v2_agent_capabilities() -> v2::schema::AgentCapabilities {
    v2::schema::AgentCapabilities::new()
        .session(
            v2::schema::SessionCapabilities::new()
                .system_prompt(v2::schema::SessionSystemPromptCapabilities::new())
                .fork(v2::schema::SessionForkCapabilities::new()),
        )
        .meta(supported_extensions())
}

pub(super) fn v1_auth_methods(
    client_caps: &v1::schema::ClientCapabilities,
) -> Vec<v1::schema::AuthMethod> {
    if !client_caps.auth.terminal {
        return Vec::new();
    }
    vec![v1::schema::AuthMethod::Terminal(
        v1::schema::AuthMethodTerminal::new(
            AUTH_METHOD_TERMINAL_LOGIN,
            rust_i18n::t!(super::strings::AUTH_SIGN_IN).as_ref(),
        )
        .description(rust_i18n::t!(super::strings::AUTH_SIGN_IN_DESCRIPTION).as_ref())
        .args(vec!["--login".to_owned()]),
    )]
}

pub(super) fn v2_auth_methods(
    client_caps: &v2::schema::ClientCapabilities,
) -> Vec<v2::schema::AuthMethod> {
    let supports_terminal = client_caps
        .auth
        .as_ref()
        .is_some_and(|auth| auth.terminal.is_some());
    if !supports_terminal {
        return Vec::new();
    }
    vec![v2::schema::AuthMethod::Terminal(
        v2::schema::AuthMethodTerminal::new(
            AUTH_METHOD_TERMINAL_LOGIN,
            rust_i18n::t!(super::strings::AUTH_SIGN_IN).as_ref(),
        )
        .description(rust_i18n::t!(super::strings::AUTH_SIGN_IN_DESCRIPTION).as_ref())
        .args(vec!["--login".to_owned()]),
    )]
}

pub(super) fn v1_supports_form_elicitation(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .elicitation
        .as_ref()
        .is_some_and(|elicitation| elicitation.form.is_some())
}

pub(super) fn v2_supports_form_elicitation(client_caps: &v2::schema::ClientCapabilities) -> bool {
    client_caps
        .elicitation
        .as_ref()
        .is_some_and(|elicitation| elicitation.form.is_some())
}

pub(super) fn v1_supports_notices(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .session
        .as_ref()
        .is_some_and(|session| session.notices.is_some())
}

pub(super) fn v1_supports_compaction(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .session
        .as_ref()
        .is_some_and(|session| session.compaction.is_some())
}

pub(super) fn v1_available_commands(
    catalog: &lh_core::api::skills::SkillCatalog,
    native_delegation: NativeDelegation,
) -> Vec<v1::schema::AvailableCommand> {
    available_commands(catalog, native_delegation)
        .into_iter()
        .map(|command| {
            let mut item = v1::schema::AvailableCommand::new(command.name, command.description);
            if let Some(hint) = command.input_hint {
                item = item.input(v1::schema::AvailableCommandInput::Unstructured(
                    v1::schema::UnstructuredCommandInput::new(hint),
                ));
            }
            item
        })
        .collect()
}

pub(super) fn v2_available_commands(
    catalog: &lh_core::api::skills::SkillCatalog,
    native_delegation: NativeDelegation,
) -> Vec<v2::schema::AvailableCommand> {
    available_commands(catalog, native_delegation)
        .into_iter()
        .map(|command| {
            let mut item = v2::schema::Command::new(command.name, command.description);
            if let Some(hint) = command.input_hint {
                item = item.input(v2::schema::AvailableCommandInput::Text(
                    v2::schema::TextCommandInput::new(hint),
                ));
            }
            v2::schema::AvailableCommand::Command(item)
        })
        .collect()
}
