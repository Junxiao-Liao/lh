use jsonwebtoken::{DecodingKey, Validation, jwk::JwkSet};
use rust_i18n::t;

use super::id_token::IdClaims;
use crate::provider::{
    ProviderError,
    http::{HttpClient, HttpRequest},
};

pub(super) struct Jwks {
    set: JwkSet,
}

pub(super) async fn fetch(http: &HttpClient, uri: &str) -> Result<Jwks, ProviderError> {
    let response = http
        .send(&HttpRequest::get(uri.to_owned()).within_lookup_time())
        .await
        .map_err(|error| ProviderError::login("openai", error.to_string()))?;
    if response.status >= 400 {
        return Err(ProviderError::login(
            "openai",
            t!(
                crate::provider::strings::JWKS_FETCH_FAILED,
                status = response.status.to_string()
            )
            .to_string(),
        ));
    }
    let set: JwkSet = serde_json::from_str(&response.body)
        .map_err(|error| ProviderError::login("openai", error.to_string()))?;
    Ok(Jwks { set })
}

impl Jwks {
    pub(super) fn verify(&self, token: &str) -> Result<IdClaims, String> {
        let header = jsonwebtoken::decode_header(token).map_err(|error| error.to_string())?;
        let kid = header
            .kid
            .ok_or_else(|| t!(crate::provider::strings::ID_TOKEN_NO_KEY_ID).to_string())?;
        let jwk = self.set.find(&kid).ok_or_else(|| {
            t!(
                crate::provider::strings::JWKS_NO_MATCHING_KEY,
                kid = kid.as_str()
            )
            .to_string()
        })?;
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
