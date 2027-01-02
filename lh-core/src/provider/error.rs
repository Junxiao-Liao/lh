use std::{error::Error, fmt, time::Duration};

use rust_i18n::t;

use super::strings::{
    PROVIDER_AUTHENTICATION, PROVIDER_CANCELLED, PROVIDER_CATALOG,
    PROVIDER_CONTEXT_LENGTH_EXCEEDED, PROVIDER_CREDIT, PROVIDER_FAILED, PROVIDER_FORBIDDEN,
    PROVIDER_INVALID_REQUEST, PROVIDER_LOGIN, PROVIDER_MODEL_NOT_FOUND, PROVIDER_NETWORK,
    PROVIDER_OUTAGE, PROVIDER_OVERLOADED, PROVIDER_QUOTA, PROVIDER_RATE_LIMITED,
    PROVIDER_REFRESH_FAILED, PROVIDER_RESOLUTION, PROVIDER_UNSUPPORTED, PROVIDER_UNTRUSTED,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Authentication,
    Forbidden,
    RateLimited,
    Quota,
    Credit,
    Overloaded,
    Outage,
    Unsupported,
    Network,
    Untrusted,
    ModelNotFound,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FactsBesideMessage {
    retry_after: Option<Duration>,
    loggable_reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub provider: Option<String>,
    pub message: String,
    pub(super) facts_beside_message: Box<FactsBesideMessage>,
    pub protocol: Option<String>,
    pub thinking_level: Option<String>,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Failed,
            provider: None,
            message: message.into(),
            facts_beside_message: Box::default(),
            protocol: None,
            thinking_level: None,
        }
    }

    pub fn of_kind(
        kind: ProviderErrorKind,
        provider: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            provider: Some(provider.into()),
            message: detail.into(),
            facts_beside_message: Box::default(),
            protocol: None,
            thinking_level: None,
        }
    }

    pub fn authentication(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Authentication, provider, detail)
    }

    pub fn quota(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Quota, provider, detail)
    }

    pub fn credit(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Credit, provider, detail)
    }

    pub fn outage(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Outage, provider, detail)
    }

    pub fn network(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Network, provider, detail)
    }

    pub fn invalid_request(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::InvalidRequest, provider, detail)
    }

    pub fn context_length_exceeded(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::ContextLengthExceeded, provider, detail)
    }

    pub fn rejected_reasoning(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::RejectedReasoning, provider, detail)
    }

    pub fn refresh_failed(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::RefreshFailed, provider, detail)
    }

    pub fn catalog(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Catalog, provider, detail)
    }

    pub fn login(provider: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Login, provider, detail)
    }

    pub fn resolution(detail: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Resolution,
            provider: None,
            message: detail.into(),
            facts_beside_message: Box::default(),
            protocol: None,
            thinking_level: None,
        }
    }

    pub fn cancelled(provider: impl Into<String>) -> Self {
        Self::of_kind(ProviderErrorKind::Cancelled, provider, "")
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

    pub fn with_retry_after(mut self, retry_after: Option<Duration>) -> Self {
        self.facts_beside_message.retry_after = retry_after;
        self
    }

    pub(super) fn with_loggable_reason(mut self, reason: impl Into<String>) -> Self {
        self.facts_beside_message.loggable_reason = reason.into();
        self
    }

    pub(crate) fn loggable_text(&self) -> String {
        self.text_with(&self.facts_beside_message.loggable_reason)
            .trim_end_matches([':', ' '])
            .to_owned()
    }

    fn text_with(&self, detail: &str) -> String {
        t!(
            message_key(self.kind),
            provider = self.provider.as_deref().unwrap_or_default(),
            detail = detail
        )
        .into_owned()
    }

    pub fn retry_after(&self) -> Option<Duration> {
        self.facts_beside_message.retry_after
    }

    pub(super) fn may_be_unsupported_format(&self) -> bool {
        matches!(
            self.kind,
            ProviderErrorKind::Unsupported
                | ProviderErrorKind::ModelNotFound
                | ProviderErrorKind::InvalidRequest
        )
    }

    pub fn is_retryable(&self) -> bool {
        match self.kind {
            ProviderErrorKind::RateLimited
            | ProviderErrorKind::Overloaded
            | ProviderErrorKind::Outage
            | ProviderErrorKind::Network => true,
            ProviderErrorKind::Quota => self.facts_beside_message.retry_after.is_some(),
            _ => false,
        }
    }
}

fn message_key(kind: ProviderErrorKind) -> &'static str {
    match kind {
        ProviderErrorKind::Authentication => PROVIDER_AUTHENTICATION,
        ProviderErrorKind::Forbidden => PROVIDER_FORBIDDEN,
        ProviderErrorKind::RateLimited => PROVIDER_RATE_LIMITED,
        ProviderErrorKind::Quota => PROVIDER_QUOTA,
        ProviderErrorKind::Credit => PROVIDER_CREDIT,
        ProviderErrorKind::Overloaded => PROVIDER_OVERLOADED,
        ProviderErrorKind::Outage => PROVIDER_OUTAGE,
        ProviderErrorKind::Unsupported => PROVIDER_UNSUPPORTED,
        ProviderErrorKind::Network => PROVIDER_NETWORK,
        ProviderErrorKind::Untrusted => PROVIDER_UNTRUSTED,
        ProviderErrorKind::ModelNotFound => PROVIDER_MODEL_NOT_FOUND,
        ProviderErrorKind::InvalidRequest | ProviderErrorKind::RejectedReasoning => {
            PROVIDER_INVALID_REQUEST
        }
        ProviderErrorKind::ContextLengthExceeded => PROVIDER_CONTEXT_LENGTH_EXCEEDED,
        ProviderErrorKind::RefreshFailed => PROVIDER_REFRESH_FAILED,
        ProviderErrorKind::Catalog => PROVIDER_CATALOG,
        ProviderErrorKind::Login => PROVIDER_LOGIN,
        ProviderErrorKind::Resolution => PROVIDER_RESOLUTION,
        ProviderErrorKind::Cancelled => PROVIDER_CANCELLED,
        ProviderErrorKind::Failed => PROVIDER_FAILED,
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text_with(&self.message))
    }
}

impl Error for ProviderError {}
