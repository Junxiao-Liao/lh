use std::fmt;

use crate::store::TimestampMs;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginTokens {
    pub access_token: Secret,
    pub refresh_token: Secret,
    pub id_token: String,
    pub client_id: String,
    pub expires_at_ms: TimestampMs,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    None,
    ApiKey { api_key: Secret },
    Login(LoginTokens),
}
