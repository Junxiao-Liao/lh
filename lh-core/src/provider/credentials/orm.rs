use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "credential"]
pub(super) struct CredentialRow {
    #[key]
    pub(super) provider_id: String,
    #[key]
    pub(super) auth_method: String,
    pub(super) api_key: Option<String>,
    pub(super) access_token: Option<String>,
    pub(super) refresh_token: Option<String>,
    pub(super) id_token: Option<String>,
    pub(super) client_id: Option<String>,
    pub(super) expires_at_ms: Option<TimestampMs>,
    pub(super) scopes: Option<String>,
    pub(super) updated_at_ms: TimestampMs,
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
    HostIdentityRow::register(set);
}
