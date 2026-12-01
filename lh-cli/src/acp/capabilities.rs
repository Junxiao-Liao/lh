use agent_client_protocol::{v1, v2};
use rust_i18n::t;

use crate::{
    commands::{ArgShape, registry},
    skills::slash_available,
};

pub const OPTION_ALLOW_ONCE: &str = "allow_once";
pub const OPTION_ALLOW_SESSION: &str = "allow_session";
pub const OPTION_ALLOW_PROJECT: &str = "allow_project";
pub const OPTION_REJECT_ONCE: &str = "reject_once";

pub const AUTH_METHOD_TERMINAL_LOGIN: &str = "login";

pub const CONFIG_MODE_ID: &str = "mode";
pub const CONFIG_MODEL_ID: &str = "model";
pub const SESSION_PLAN_ID: &str = "session-plan";

pub fn v1_agent_info() -> v1::schema::Implementation {
    v1::schema::Implementation::new("lh", crate::update::current_version()).title("lh")
}

pub fn v2_agent_info() -> v2::schema::Implementation {
    v2::schema::Implementation::new("lh", crate::update::current_version()).title("lh")
}

pub fn v1_agent_capabilities() -> v1::schema::AgentCapabilities {
    let session = v1::schema::SessionCapabilities::new()
        .list(v1::schema::SessionListCapabilities::new())
        .resume(v1::schema::SessionResumeCapabilities::new())
        .close(v1::schema::SessionCloseCapabilities::new());
    v1::schema::AgentCapabilities::new()
        .load_session(true)
        .session_capabilities(session)
}

pub fn v2_agent_capabilities() -> v2::schema::AgentCapabilities {
    v2::schema::AgentCapabilities::new().session(v2::schema::SessionCapabilities::new())
}

pub fn v1_auth_methods(
    client_caps: &v1::schema::ClientCapabilities,
) -> Vec<v1::schema::AuthMethod> {
    if !client_caps.auth.terminal {
        return Vec::new();
    }
    vec![v1::schema::AuthMethod::Terminal(
        v1::schema::AuthMethodTerminal::new(AUTH_METHOD_TERMINAL_LOGIN, "Sign in with lh")
            .description("Launch `lh login` to sign in to a model provider")
            .args(vec!["login".to_owned()]),
    )]
}

pub fn v2_auth_methods(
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
        v2::schema::AuthMethodTerminal::new(AUTH_METHOD_TERMINAL_LOGIN, "Sign in with lh")
            .description("Launch `lh login` to sign in to a model provider")
            .args(vec!["login".to_owned()]),
    )]
}

pub fn v1_supports_form_elicitation(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .elicitation
        .as_ref()
        .is_some_and(|elicitation| elicitation.form.is_some())
}

pub fn v2_supports_form_elicitation(client_caps: &v2::schema::ClientCapabilities) -> bool {
    client_caps
        .elicitation
        .as_ref()
        .is_some_and(|elicitation| elicitation.form.is_some())
}

pub fn v1_supports_notices(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .session
        .as_ref()
        .is_some_and(|session| session.notices.is_some())
}

pub fn v1_supports_compaction(client_caps: &v1::schema::ClientCapabilities) -> bool {
    client_caps
        .session
        .as_ref()
        .is_some_and(|session| session.compaction.is_some())
}

pub fn v1_available_commands(
    catalog: &lh_core::SkillCatalog,
) -> Vec<v1::schema::AvailableCommand> {
    let mut items: Vec<_> = registry()
        .into_iter()
        .filter(|command| command.name != "skills")
        .map(|command| {
            let mut item = v1::schema::AvailableCommand::new(
                command.name,
                t!(command.description_key).to_string(),
            );
            if let Some(hint) = command_input_hint(command.args) {
                item = item.input(v1::schema::AvailableCommandInput::Unstructured(
                    v1::schema::UnstructuredCommandInput::new(hint),
                ));
            }
            item
        })
        .collect();
    for skill in catalog
        .summaries
        .iter()
        .filter(|skill| slash_available(&skill.name))
    {
        items.push(
            v1::schema::AvailableCommand::new(
                skill.name.clone(),
                skill.description.clone(),
            )
            .input(v1::schema::AvailableCommandInput::Unstructured(
                v1::schema::UnstructuredCommandInput::new(
                    t!(crate::skills::strings::ARGS_HINT).to_string(),
                ),
            )),
        );
    }
    items
}

pub fn v2_available_commands(
    catalog: &lh_core::SkillCatalog,
) -> Vec<v2::schema::AvailableCommand> {
    let mut items: Vec<_> = registry()
        .into_iter()
        .filter(|command| command.name != "skills")
        .map(|command| {
            let mut item =
                v2::schema::Command::new(command.name, t!(command.description_key).to_string());
            if let Some(hint) = command_input_hint(command.args) {
                item = item.input(v2::schema::AvailableCommandInput::Text(
                    v2::schema::TextCommandInput::new(hint),
                ));
            }
            v2::schema::AvailableCommand::Command(item)
        })
        .collect();
    for skill in catalog
        .summaries
        .iter()
        .filter(|skill| slash_available(&skill.name))
    {
        items.push(v2::schema::AvailableCommand::Command(
            v2::schema::Command::new(skill.name.clone(), skill.description.clone()).input(
                v2::schema::AvailableCommandInput::Text(v2::schema::TextCommandInput::new(
                    t!(crate::skills::strings::ARGS_HINT).to_string(),
                )),
            ),
        ));
    }
    items
}

fn command_input_hint(shape: ArgShape) -> Option<&'static str> {
    match shape {
        ArgShape::None => None,
        ArgShape::Text => Some("arguments"),
        ArgShape::Selection => Some("selection"),
        ArgShape::ChoiceThenText => Some("choice and arguments"),
    }
}
