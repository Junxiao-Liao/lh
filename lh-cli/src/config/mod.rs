mod edit;
mod extension_drawer;
mod extension_view;
mod grants;
mod key_catalog;
mod mcp_servers;
mod model;
mod pages_automation;
mod pages_core;
mod pages_workspace;
mod render_chrome;
mod render_edit;
mod render_list;
mod scope;
pub mod strings;
mod surface;

pub use extension_drawer::{ExtensionConfigApply, ExtensionDrawerField, ExtensionDrawerState};
pub use extension_view::{
    ConfigSnapshot, ExtensionSecretSummary, ExtensionSummary, ExtensionToolInfo,
};
pub use grants::{
    GrantEntry, GrantTarget, grant_label, load_grants, load_project_grants, revoke_grant,
    scope_label,
};
pub use key_catalog::{build_config_keys, wire_protocol_options};
pub use mcp_servers::McpServerChange;
pub use model::{
    ConfigEdit, ConfigItem, ConfigItemAction, ConfigOutcome, ConfigPageGroup, ConfigPageId,
    ConfigPane, ConfigRoute, KeyRow,
};
pub use render_chrome::{config_hint_key, draw_config_screen};
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::ConfigSurface;
