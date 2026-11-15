/// A provider declared as manifest data: an endpoint, a wire format name, a
/// catalog source and one auth method. Core reads it and performs every request
/// itself; the declaration grants the declaring extension no network,
/// credential or request access. API-key and subscription access to the same
/// service are separate declarations (for example `openai-key` and
/// `openai-login`); a provider carries exactly one auth method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    pub id: String,
    pub base_url: String,
    pub format: String,
    pub catalog_url: String,
    pub catalog_reader: String,
    pub auth: AuthEntry,
}

/// The authentication method a provider supports, tagged by kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthEntry {
    ApiKey,
    Login { flow: String },
}

impl AuthEntry {
    /// The credential-store method name: `api-key` for an API key, the flow name
    /// for a subscription login. Keys a credential row by provider id and this.
    pub fn method_name(&self) -> &str {
        match self {
            Self::ApiKey => "api-key",
            Self::Login { flow } => flow,
        }
    }

    pub fn is_login(&self) -> bool {
        matches!(self, Self::Login { .. })
    }
}
