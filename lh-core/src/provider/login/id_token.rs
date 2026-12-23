use rust_i18n::t;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub(super) struct IdClaims {
    pub sub: String,
    pub iss: String,
    pub aud: Audience,
    pub exp: i64,
    #[serde(default)]
    pub nonce: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, audience: &str) -> bool {
        match self {
            Self::One(value) => value == audience,
            Self::Many(values) => values.iter().any(|value| value == audience),
        }
    }
}

pub(super) fn validate_claims(
    claims: &IdClaims,
    issuer: &str,
    audience: &str,
    nonce: &str,
    now_seconds: i64,
) -> Result<(), String> {
    if claims.iss != issuer {
        return Err(t!(
            crate::provider::strings::ID_TOKEN_ISSUER,
            actual = claims.iss.as_str(),
            expected = issuer
        )
        .to_string());
    }
    if !claims.aud.contains(audience) {
        return Err(t!(crate::provider::strings::ID_TOKEN_AUDIENCE).to_string());
    }
    if claims.exp <= now_seconds {
        return Err(t!(crate::provider::strings::ID_TOKEN_EXPIRED).to_string());
    }
    if claims.nonce.as_deref() != Some(nonce) {
        return Err(t!(crate::provider::strings::ID_TOKEN_NONCE).to_string());
    }
    if claims.sub.is_empty() {
        return Err(t!(crate::provider::strings::ID_TOKEN_NO_SUBJECT).to_string());
    }
    Ok(())
}
