mod extension_view;
mod external_agent_form;
mod grants;
mod pages;
mod render;
mod scope;
pub mod strings;
mod surface;

pub use extension_view::{ConfigSnapshot, ExtensionSummary, ExtensionToolInfo};
pub use external_agent_form::{ExternalAgentForm, ExternalAgentSpec, ExternalAgentStep};
pub use grants::{
    GrantEntry, GrantTarget, grant_label, load_grants, load_project_grants, revoke_grant,
    scope_label,
};
pub use pages::{ConfigItem, ConfigItemAction, ConfigPageGroup, ConfigPageId, ConfigRoute};
pub use render::{ConfigRenderMeta, footer_hint, render};
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::{ConfigEdit, ConfigOutcome, ConfigSurface, KeyRow};
