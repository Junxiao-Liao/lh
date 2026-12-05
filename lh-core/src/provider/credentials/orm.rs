use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum CredentialKindRow {
    #[column(variant = "none")]
    None,
    #[column(variant = "api-key")]
    ApiKey,
    #[column(variant = "login")]
    Login,
}

#[derive(Debug, Model)]
#[table = "credential"]
pub(super) struct CredentialRow {
    #[key]
    pub(super) provider_id: String,
    #[key]
    pub(super) auth_method: String,
    pub(super) kind: CredentialKindRow,
    pub(super) api_key: Option<String>,
    pub(super) access_token: Option<String>,
    pub(super) refresh_token: Option<String>,
    pub(super) id_token: Option<String>,
    pub(super) client_id: Option<String>,
    pub(super) expires_at_ms: Option<TimestampMs>,
    pub(super) updated_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "credential_scope"]
pub(super) struct CredentialScopeRow {
    #[key]
    pub(super) provider_id: String,
    #[key]
    pub(super) auth_method: String,
    #[key]
    pub(super) position: i64,
    pub(super) scope: String,
}

#[derive(Debug, Model)]
#[table = "host_identity"]
pub(super) struct HostIdentityRow {
    #[key]
    pub(super) id: String,
    pub(super) host_id: String,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    CredentialRow::register(set);
    CredentialScopeRow::register(set);
    HostIdentityRow::register(set);
}
