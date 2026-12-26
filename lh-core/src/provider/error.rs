use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::{
    PROVIDER_AUTHENTICATION, PROVIDER_CANCELLED, PROVIDER_CATALOG,
    PROVIDER_CONTEXT_LENGTH_EXCEEDED, PROVIDER_CREDIT, PROVIDER_FAILED, PROVIDER_INVALID_REQUEST,
    PROVIDER_LOGIN, PROVIDER_NETWORK, PROVIDER_OUTAGE, PROVIDER_QUOTA, PROVIDER_REFRESH_FAILED,
    PROVIDER_RESOLUTION,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Authentication,
    Quota,
    Credit,
    Outage,
    Network,
    InvalidRequest,
    ContextLengthExceeded,
    RejectedReasoning,
    RefreshFailed,
    Catalog,
    Login,
    Resolution,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub provider: Option<String>,
    pub message: String,
    pub protocol: Option<String>,
    pub thinking_level: Option<String>,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Failed,
            provider: None,
            message: message.into(),
            protocol: None,
            thinking_level: None,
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
            protocol: None,
            thinking_level: None,
        }
    }

    pub fn authentication(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Authentication, provider, detail)
    }

    pub fn quota(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Quota, provider, detail)
    }

    pub fn credit(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Credit, provider, detail)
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

    pub fn context_length_exceeded(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::ContextLengthExceeded, provider, detail)
    }

    pub fn rejected_reasoning(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::RejectedReasoning, provider, detail)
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
            protocol: None,
            thinking_level: None,
        }
    }

    pub fn cancelled(provider: impl Into<String>) -> Self {
        Self::classified(ProviderErrorKind::Cancelled, provider, "")
    }

    pub fn with_request_metadata(
        mut self,
        protocol: impl Into<String>,
        thinking_level: Option<String>,
    ) -> Self {
        self.protocol = Some(protocol.into());
        self.thinking_level = thinking_level;
        self
    }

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
            ProviderErrorKind::Credit => t!(PROVIDER_CREDIT, provider = provider, detail = detail),
            ProviderErrorKind::Outage => t!(PROVIDER_OUTAGE, provider = provider, detail = detail),
            ProviderErrorKind::Network => {
                t!(PROVIDER_NETWORK, provider = provider, detail = detail)
            }
            ProviderErrorKind::InvalidRequest | ProviderErrorKind::RejectedReasoning => {
                t!(
                    PROVIDER_INVALID_REQUEST,
                    provider = provider,
                    detail = detail
                )
            }
            ProviderErrorKind::ContextLengthExceeded => {
                t!(
                    PROVIDER_CONTEXT_LENGTH_EXCEEDED,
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
