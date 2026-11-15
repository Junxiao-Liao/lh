use std::fmt;

use crate::store::TimestampMs;

/// A secret value whose Debug rendering is redacted, so a credential cannot leak
/// into a log, error or tool result through accidental formatting. Access is
/// explicit through `expose`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(<redacted>)")
    }
}

/// The tokens a subscription login stores. The refresh token rotates on each
/// refresh; the ID token is retained for reauthorization hints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginTokens {
    pub access_token: Secret,
    pub refresh_token: Secret,
    pub id_token: String,
    pub client_id: String,
    pub expires_at_ms: TimestampMs,
    pub scopes: Vec<String>,
}

/// One stored credential, keyed by provider id and auth method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    ApiKey { api_key: Secret },
    Login(LoginTokens),
}
