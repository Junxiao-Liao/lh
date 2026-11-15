//! The host's stable opaque identifier, generated once and persisted for reuse
//! across sign-ins. A UUIDv4 URN is the supported format.

use crate::provider::{ProviderError, credentials::CredentialStore};

pub async fn ensure_host_id(store: &CredentialStore) -> Result<String, ProviderError> {
    if let Some(host_id) = store
        .read_host_id()
        .await
        .map_err(|error| ProviderError::login("openai", error.to_string()))?
    {
        return Ok(host_id);
    }
    let host_id = format!("urn:uuid:{}", uuid::Uuid::new_v4());
    store
        .write_host_id(&host_id)
        .await
        .map_err(|error| ProviderError::login("openai", error.to_string()))?;
    Ok(host_id)
}
