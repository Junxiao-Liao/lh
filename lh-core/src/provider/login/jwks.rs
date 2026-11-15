//! JWKS fetch and ID-token signature verification. The keys are fetched from the
//! issuer's published JWKS URI; verification uses the ring-backed RS256 path.

use jsonwebtoken::{DecodingKey, Validation, jwk::JwkSet};

use super::id_token::IdClaims;
use crate::provider::{
    ProviderError,
    http::{HttpClient, HttpRequest},
};

pub struct Jwks {
    set: JwkSet,
}

pub async fn fetch(http: &HttpClient, uri: &str) -> Result<Jwks, ProviderError> {
    let uri = uri.to_owned();
    let http = http.clone();
    let response = tokio::task::spawn_blocking(move || http.send(&HttpRequest::get(uri)))
        .await
        .map_err(|error| ProviderError::login("openai", error.to_string()))?
        .map_err(|error| ProviderError::login("openai", error.to_string()))?;
    if response.status >= 400 {
        return Err(ProviderError::login(
            "openai",
            format!("jwks fetch returned {}", response.status),
        ));
    }
    let set: JwkSet = serde_json::from_str(&response.body)
        .map_err(|error| ProviderError::login("openai", error.to_string()))?;
    Ok(Jwks { set })
}

impl Jwks {
    /// Verifies the signature and decodes the claims. Issuer, audience, expiry
    /// and nonce are checked separately by the pure claims validation.
    pub fn verify(&self, token: &str) -> Result<IdClaims, String> {
        let header = jsonwebtoken::decode_header(token).map_err(|error| error.to_string())?;
        let kid = header
            .kid
            .ok_or_else(|| "id token has no key id".to_owned())?;
        let jwk = self
            .set
            .find(&kid)
            .ok_or_else(|| format!("no JWKS key matches {kid}"))?;
        let key = DecodingKey::from_jwk(jwk).map_err(|error| error.to_string())?;
        let mut validation = Validation::new(header.alg);
        validation.validate_exp = false;
        validation.validate_aud = false;
        validation.required_spec_claims.clear();
        let data = jsonwebtoken::decode::<IdClaims>(token, &key, &validation)
            .map_err(|error| error.to_string())?;
        Ok(data.claims)
    }
}
