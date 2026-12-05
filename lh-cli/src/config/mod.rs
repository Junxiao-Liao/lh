mod edit;
mod extension_view;
mod grants;
mod key_catalog;
mod model;
mod pages_automation;
mod pages_core;
mod pages_workspace;
mod path_probe;
mod render_chrome;
mod render_edit;
mod render_list;
mod scope;
pub mod strings;
mod surface;

pub use extension_view::{
    AcpAgentSummary, ConfigSnapshot, ExtensionSummary, ExtensionToolInfo,
};
pub use grants::{
    GrantEntry, GrantTarget, grant_label, load_grants, load_project_grants, revoke_grant,
    scope_label,
};
pub use key_catalog::{build_config_keys, wire_protocol_options};
pub use model::{
    ConfigEdit, ConfigItem, ConfigItemAction, ConfigOutcome, ConfigPageGroup, ConfigPageId,
    ConfigPane, ConfigRoute, KeyRow,
};
pub use path_probe::find_in_path;
pub use render_chrome::{config_hint_key, draw_config_screen};
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::ConfigSurface;
