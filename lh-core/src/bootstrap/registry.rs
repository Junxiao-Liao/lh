use crate::{
    agents, compaction, configuration, dynamic_workflows, entry_tree, extensions, input_admission,
    mcp, provider, session, session_debug_log, session_goal, session_plan,
    tools::{approval, edit, results, tasks},
};

pub(super) fn project_models() -> toasty::ModelSet {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    provider::protocol::register(&mut models);
    approval::register_project(&mut models);
    extensions::register_project(&mut models);
    mcp::register_project(&mut models);
    models
}

pub(super) fn user_models() -> toasty::ModelSet {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    provider::protocol::register(&mut models);
    provider::catalog::register(&mut models);
    extensions::register_user(&mut models);
    mcp::register_user(&mut models);
    models
}

pub(super) fn auth_models() -> toasty::ModelSet {
    let mut models = toasty::ModelSet::new();
    provider::credentials::register(&mut models);
    models
}

pub(super) fn session_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    session::register(&mut set);
    entry_tree::register(&mut set);
    input_admission::register(&mut set);
    session_plan::register(&mut set);
    session_goal::register(&mut set);
    session::turn_loop::register(&mut set);
    results::register(&mut set);
    tasks::register(&mut set);
    approval::register_session(&mut set);
    approval::register_decisions(&mut set);
    agents::register(&mut set);
    dynamic_workflows::register(&mut set);
    set
}

#[cfg(feature = "sandbox")]
fn sandbox_config_keys() -> Vec<configuration::KeyEntry> {
    crate::sandbox::keys::config_keys()
}

#[cfg(not(feature = "sandbox"))]
fn sandbox_config_keys() -> Vec<configuration::KeyEntry> {
    Vec::new()
}

pub(super) fn configuration_keys() -> Vec<configuration::KeyEntry> {
    let mut keys = configuration::config_keys();
    keys.extend(agents::keys::config_keys());
    keys.extend(dynamic_workflows::config_keys());
    keys.extend(approval::config_keys());
    keys.extend(provider::keys::config_keys());
    keys.extend(compaction::config_keys());
    keys.extend(edit::config_keys());
    keys.extend(tasks::config_keys());
    keys.extend(session_goal::config_keys());
    keys.extend(session_debug_log::config_keys());
    keys.extend(sandbox_config_keys());
    keys
}

pub(super) fn configuration_families() -> Vec<configuration::KeyFamily> {
    configuration::config_families()
}
