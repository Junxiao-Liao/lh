/// A provider declared as manifest data: an endpoint, a wire format name, a
/// catalog source and tagged auth entries. Core reads it and performs every
/// request itself; the declaration grants the declaring extension no network,
/// credential or request access. Resolution and the wire formats themselves
/// arrive with the provider feature's first consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    pub id: String,
    pub base_url: String,
    pub format: String,
    pub catalog_url: String,
    pub catalog_reader: String,
    pub auth: Vec<AuthEntry>,
}

/// One authentication method a provider supports, tagged by kind so an API key
/// and a subscription login can sit side by side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthEntry {
    ApiKey,
    Login { flow: String },
}
