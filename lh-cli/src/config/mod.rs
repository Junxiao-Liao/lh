//! Configuration surface: the moved scope policy, the `/config` state, grant
//! listing/revocation and rendering.

mod grants;
mod render;
mod scope;
pub mod strings;
mod surface;

pub use grants::{
    GrantEntry, GrantTarget, grant_label, load_grants, load_project_grants, revoke_grant,
    scope_label, trust_label,
};
pub use render::render;
pub use scope::{ScopeChoice, ScopePolicy, ScopeRequired};
pub use surface::{ADD_KEY_ROW, ConfigEdit, ConfigOutcome, ConfigSurface, ConfigView, KeyRow};