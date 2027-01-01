mod auth_headers;
pub(crate) mod catalog;
mod compatible_service;
pub(crate) mod credentials;
mod decision;
mod decision_provider;
mod declaration;
mod declared_provider;
mod error;
mod estimate;
mod factory;
mod format_resolution;
pub(crate) mod formats;
pub(crate) mod http;
pub(crate) mod keys;
mod learned_models;
pub(crate) mod login;
pub(crate) mod protocol;
mod requests;
mod resilience;
mod resolution;
mod strings;
mod swappable;
mod thinking;
mod types;

pub use auth_headers::auth_headers;
pub use catalog::{
    CatalogFetcher, CatalogRead, CatalogReader, CatalogStore, ReaderRegistry, infer_thinking,
};
pub use compatible_service::{CompatibleService, FORMATS_OF_COMPATIBLE_SERVICES};
pub use credentials::{
    Credential, CredentialStore, LoginTokens, Secret, extension_secret_provider_id,
    resolve_credential,
};
pub use decision::{DecisionChoice, DecisionModel, DecisionRequest, DecisionResponse};
pub use decision_provider::DecisionProvider;
pub use declaration::{AuthEntry, FormatRule, ProviderDeclaration};
pub use declared_provider::DeclaredProvider;
pub use error::{ProviderError, ProviderErrorKind};
pub(crate) use estimate::{
    CHARACTERS_PER_TOKEN, TOKENS_AROUND_A_MESSAGE, TOKENS_OF_AN_IMAGE, estimate_message_tokens,
    estimate_reasoning_tokens, estimate_request_tokens, estimate_text_tokens, estimate_tool_tokens,
};
pub use factory::{ProviderFactory, ResolvedProvider};
pub(crate) use format_resolution::resolve_effective_format_name;
pub(crate) use http::{SseEvent, SseParser};
pub use http::{build_http_client, network_failure_reason};
pub(crate) use keys::ProtocolKey;
pub use login::{Endpoints, LoginAttempt, LoginFlow, LoginRegistry, OpenAiLogin};
pub use protocol::{ModelProtocolOverride, ModelProtocolStore, ProtocolStoreError, WireProtocol};
pub use requests::Provider;
pub(crate) use requests::{ModelRequestRecord, complete_answer};
pub use resolution::ProviderSet;
pub(crate) use swappable::SwappableProvider;
pub use thinking::{ThinkingStyle, ThinkingValue, select_level};
use types::UNKNOWN_OUTPUT_LIMIT;
pub use types::{
    FinishReason, ImagePart, ModelCapabilities, ModelEntry, ModelMessage, ModelReference,
    ModelRequest, ModelResponse, ModelStreamEvent, ReasoningBlock, RequestPause, ResponseFormat,
    RetryPatience, ToolCall, ToolDefinition, ToolUse, Usage,
};
