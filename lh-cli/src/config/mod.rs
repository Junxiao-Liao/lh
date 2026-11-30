mod extension_view;
mod external_agent_form;
mod grants;
mod pages;
mod path_probe;
mod render;
mod scope;
pub mod strings;
mod surface;
mod viewport;

pub use extension_view::{
    AcpAgentSummary, ConfigSnapshot, ExtensionSummary, ExtensionToolInfo,
};
pub use external_agent_form::{ExternalAgentForm, ExternalAgentSpec, ExternalAgentStep};
pub use grants::{
    GrantEntry, GrantTarget, grant_label, load_grants, load_project_grants, revoke_grant,
    scope_label,
};
pub use pages::{ConfigItem, ConfigItemAction, ConfigPageGroup, ConfigPageId, ConfigRoute};
pub use path_probe::find_in_path;
pub use render::{config_hint_key, draw_config_screen};
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::{ConfigEdit, ConfigOutcome, ConfigPane, ConfigSurface, KeyRow};
