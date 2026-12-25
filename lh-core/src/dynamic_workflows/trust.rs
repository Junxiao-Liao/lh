use rust_i18n::t;
use sha2::{Digest, Sha256};

use crate::{extensions::TrustDecider, store::TimestampMs};

use super::error::DynamicWorkflowsError;

pub(super) fn trust_key(name: &str) -> String {
    format!("dynamic-workflow:{name}")
}

pub(super) fn source_hash(source: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub async fn ensure_trusted(
    store: &crate::extensions::manifest::TrustStore,
    decider: &dyn TrustDecider,
    name: &str,
    source: &str,
    now: TimestampMs,
) -> Result<bool, DynamicWorkflowsError> {
    let key = trust_key(name);
    let hash = source_hash(source);
    let trusted =
        store
            .is_trusted(&key, &hash)
            .await
            .map_err(|error| DynamicWorkflowsError::Trust {
                detail: error.to_string(),
            })?;
    if trusted {
        return Ok(true);
    }
    let summary = format!(
        "{}\n\n{source}",
        t!(super::strings::TRUST_SUBJECT, name = name)
    );
    if !decider.decide(name, &summary).await {
        return Ok(false);
    }
    store
        .trust(&key, &hash, now)
        .await
        .map_err(|error| DynamicWorkflowsError::Trust {
            detail: error.to_string(),
        })?;
    Ok(true)
}
