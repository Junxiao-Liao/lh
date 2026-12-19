pub mod catalog;
mod complete;
pub mod credentials;
mod decision;
mod decision_provider;
mod declaration;
mod declared_provider;
mod error;
mod estimate;
mod factory;
mod format_resolution;
pub mod formats;
pub mod http;
pub(crate) mod keys;
pub mod login;
pub mod protocol;
mod resolution;
mod strings;
mod swappable;
mod thinking;
mod types;

pub use catalog::{
    CatalogFetcher, CatalogRead, CatalogReader, CatalogStore, ReaderRegistry, infer_thinking,
};
pub use complete::Provider;
pub use credentials::{
    Credential, CredentialStore, LoginTokens, Secret, api_key_env_var, resolve_credential,
};
pub use decision::{DecisionChoice, DecisionModel, DecisionRequest, DecisionResponse};
pub use decision_provider::DecisionProvider;
pub use declaration::{AuthEntry, FormatRule, ProviderDeclaration};
pub use declared_provider::{DeclaredProvider, auth_headers};
pub use error::{ProviderError, ProviderErrorKind};
pub use estimate::{
    estimate_message_tokens, estimate_request_tokens, estimate_text_tokens, estimate_tool_tokens,
};
pub use factory::{ProviderFactory, ResolvedProvider};
pub use format_resolution::resolve_effective_format_name;
pub use keys::{ProtocolKey, ThinkingKey};
pub use login::{Endpoints, LoginAttempt, LoginFlow, LoginRegistry, OpenAiLogin};
pub use protocol::{ModelProtocolOverride, ModelProtocolStore, ProtocolStoreError, WireProtocol};
pub use resolution::ProviderSet;
pub use swappable::SwappableProvider;
pub use thinking::{ThinkingStyle, ThinkingValue, select_level};
pub use types::{
    FinishReason, ImagePart, ModelCapabilities, ModelEntry, ModelMessage, ModelReference,
    ModelRequest, ModelResponse, ModelStreamEvent, ReasoningBlock, ResponseFormat, ToolCall,
    ToolDefinition, Usage,
};
