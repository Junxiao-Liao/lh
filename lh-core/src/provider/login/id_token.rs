//! Pure ID-token claims validation. Signature verification lives in the JWKS
//! module; this checks the issuer, audience, expiry, nonce and subject once the
//! token has been decoded.

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct IdClaims {
    pub sub: String,
    pub iss: String,
    pub aud: Audience,
    pub exp: i64,
    #[serde(default)]
    pub nonce: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Audience {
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

pub fn validate_claims(
    claims: &IdClaims,
    issuer: &str,
    audience: &str,
    nonce: &str,
    now_seconds: i64,
) -> Result<(), String> {
    if claims.iss != issuer {
        return Err(format!("id token issuer {} is not {issuer}", claims.iss));
    }
    if !claims.aud.contains(audience) {
        return Err("id token audience does not match the issued client".to_owned());
    }
    if claims.exp <= now_seconds {
        return Err("id token is expired".to_owned());
    }
    if claims.nonce.as_deref() != Some(nonce) {
        return Err("id token nonce does not match the attempt".to_owned());
    }
    if claims.sub.is_empty() {
        return Err("id token has no subject".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn claims() -> IdClaims {
        IdClaims {
            sub: "user-1".to_owned(),
            iss: "https://auth.openai.com".to_owned(),
            aud: Audience::One("oaiapp_1".to_owned()),
            exp: 2000,
            nonce: Some("nonce-1".to_owned()),
        }
    }

    #[test]
    fn valid_claims_pass() {
        assert!(
            validate_claims(
                &claims(),
                "https://auth.openai.com",
                "oaiapp_1",
                "nonce-1",
                1000
            )
            .is_ok()
        );
    }

    #[test]
    fn a_wrong_issuer_audience_nonce_or_expiry_fails() {
        assert!(validate_claims(&claims(), "other", "oaiapp_1", "nonce-1", 1000).is_err());
        assert!(
            validate_claims(
                &claims(),
                "https://auth.openai.com",
                "other",
                "nonce-1",
                1000
            )
            .is_err()
        );
        assert!(
            validate_claims(
                &claims(),
                "https://auth.openai.com",
                "oaiapp_1",
                "other",
                1000
            )
            .is_err()
        );
        assert!(
            validate_claims(
                &claims(),
                "https://auth.openai.com",
                "oaiapp_1",
                "nonce-1",
                3000
            )
            .is_err()
        );
    }
}
