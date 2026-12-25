mod choice_values;
mod drawer_items;
mod edit;
mod extension_drawer;
mod extension_view;
mod grants;
mod key_catalog;
mod mcp_servers;
mod model;
mod number_settings;
mod pages_automation;
mod pages_core;
mod pages_extensions;
mod pages_storage;
mod render;
mod scope;
pub mod strings;
mod surface;

pub use choice_values::{choice_values, value_meaning};
pub use extension_drawer::{ExtensionConfigApply, ExtensionDrawerField, ExtensionDrawerState};
pub use extension_view::{
    ConfigSnapshot, ExtensionSecretSummary, ExtensionSummary, ExtensionToolInfo,
};
pub use grants::{
    GrantEntry, GrantTarget, load_grants, load_project_grants, revoke_grant, scope_label,
};
pub use key_catalog::{build_config_keys, wire_protocol_options};
pub use mcp_servers::McpServerChange;
pub use model::{
    ConfigEdit, ConfigItem, ConfigItemAction, ConfigOutcome, ConfigPageId, ConfigPane, ConfigRoute,
    KeyRow,
};
pub use render::draw_config_screen;
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::{ConfigSurface, has_two_panes};
