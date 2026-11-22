//! Project workflow trust: the same one-time decision as project extensions,
//! keyed by a workflow-prefixed name and the source hash so an edit re-prompts.
//! User-owned scripts never pass through here.

use sha2::{Digest, Sha256};

use crate::{extensions::TrustDecider, store::TimestampMs};

use super::error::WorkflowsError;

pub fn trust_key(name: &str) -> String {
    format!("workflow:{name}")
}

pub fn source_hash(source: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Returns whether the project script may load: already trusted, or the
/// decider approves and the trust row is recorded. A refused decision loads
/// nothing and is not recorded.
pub async fn ensure_trusted(
    store: &crate::extensions::manifest::TrustStore,
    decider: &dyn TrustDecider,
    name: &str,
    source: &str,
    now: TimestampMs,
) -> Result<bool, WorkflowsError> {
    let key = trust_key(name);
    let hash = source_hash(source);
    let trusted = store
        .is_trusted(&key, &hash)
        .await
        .map_err(|error| WorkflowsError::Trust {
            detail: error.to_string(),
        })?;
    if trusted {
        return Ok(true);
    }
    if !decider.decide(&key, &format!("workflow {name}")).await {
        return Ok(false);
    }
    store
        .trust(&key, &hash, now)
        .await
        .map_err(|error| WorkflowsError::Trust {
            detail: error.to_string(),
        })?;
    Ok(true)
}