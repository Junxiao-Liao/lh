use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::{
    PROVIDER_AUTHENTICATION, PROVIDER_CANCELLED, PROVIDER_CATALOG, PROVIDER_FAILED,
    PROVIDER_INVALID_REQUEST, PROVIDER_LOGIN, PROVIDER_NETWORK, PROVIDER_OUTAGE, PROVIDER_QUOTA,
    PROVIDER_REFRESH_FAILED, PROVIDER_RESOLUTION,
};

/// The distinguishable failure classes a provider request can produce. Keeping
/// them separate lets the request layer refresh once on authentication failure,
/// back off on quota/outage/network, and refuse an invalid request without
/// retrying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Authentication,
    Quota,
    Outage,
    Network,
    InvalidRequest,
    RefreshFailed,
    Catalog,
    Login,
    Resolution,
    Cancelled,
    Failed,
}

/// A provider failure. `provider` names the declaration and `message` is
/// diagnostic text; neither may carry a secret value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub provider: Option<String>,
    pub message: String,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Failed,
            provider: None,
            message: message.into(),
        }
    }

    fn classified(
        kind: ProviderErrorKind,
        provider: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            provider: Some(provider.into()),
            message: detail.into(),
        }
    }

    pub fn authentication(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Authentication, provider, detail)
    }

    pub fn quota(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Quota, provider, detail)
    }

    pub fn outage(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Outage, provider, detail)
    }

    pub fn network(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Network, provider, detail)
    }

    pub fn invalid_request(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::InvalidRequest, provider, detail)
    }

    pub fn refresh_failed(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::RefreshFailed, provider, detail)
    }

    pub fn catalog(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Catalog, provider, detail)
    }

    pub fn login(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Login, provider, detail)
    }

    pub fn resolution(detail: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Resolution,
            provider: None,
            message: detail.into(),
        }
    }

    pub fn cancelled(provider: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Cancelled, provider, "")
    }

    /// Whether the request layer may retry this failure with backoff. An
    /// authentication failure is handled by a single refresh, not a blind retry.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            ProviderErrorKind::Quota | ProviderErrorKind::Outage | ProviderErrorKind::Network
        )
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let provider = self.provider.as_deref().unwrap_or("");
        let detail = self.message.as_str();
        let text = match self.kind {
            ProviderErrorKind::Authentication => {
                t!(
                    PROVIDER_AUTHENTICATION,
                    provider = provider,
                    detail = detail
                )
            }
            ProviderErrorKind::Quota => t!(PROVIDER_QUOTA, provider = provider, detail = detail),
            ProviderErrorKind::Outage => t!(PROVIDER_OUTAGE, provider = provider, detail = detail),
            ProviderErrorKind::Network => {
                t!(PROVIDER_NETWORK, provider = provider, detail = detail)
            }
            ProviderErrorKind::InvalidRequest => {
                t!(
                    PROVIDER_INVALID_REQUEST,
                    provider = provider,
                    detail = detail
                )
            }
            ProviderErrorKind::RefreshFailed => {
                t!(
                    PROVIDER_REFRESH_FAILED,
                    provider = provider,
                    detail = detail
                )
            }
            ProviderErrorKind::Catalog => {
                t!(PROVIDER_CATALOG, provider = provider, detail = detail)
            }
            ProviderErrorKind::Login => t!(PROVIDER_LOGIN, provider = provider, detail = detail),
            ProviderErrorKind::Resolution => t!(PROVIDER_RESOLUTION, detail = detail),
            ProviderErrorKind::Cancelled => t!(PROVIDER_CANCELLED, provider = provider),
            ProviderErrorKind::Failed => t!(PROVIDER_FAILED, message = detail),
        };
        f.write_str(&text)
    }
}

impl Error for ProviderError {}
