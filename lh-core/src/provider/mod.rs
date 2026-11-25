mod bundled;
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
pub mod formats;
pub mod http;
pub(crate) mod keys;
pub mod login;
mod resolution;
mod strings;
mod thinking;
mod types;

pub use catalog::{CatalogFetcher, CatalogRead, CatalogReader, CatalogStore, ReaderRegistry};
pub use complete::Provider;
pub use credentials::{
    Credential, CredentialError, CredentialStore, LoginTokens, Secret, api_key_env_var,
    resolve_credential,
};
pub use decision::{
    DecisionAnswer, DecisionChoice, DecisionModel, DecisionRequest, DecisionResponse,
};
pub use decision_provider::DecisionProvider;
pub use declaration::{AuthEntry, ProviderDeclaration};
pub use declared_provider::{DeclaredProvider, auth_headers};
pub use error::{ProviderError, ProviderErrorKind};
pub use estimate::{
    estimate_message_tokens, estimate_request_tokens, estimate_text_tokens, estimate_tool_tokens,
};
pub use factory::{ProviderFactory, ResolvedProvider};
pub use keys::{ModelKey, ThinkingKey};
pub use login::{Endpoints, FLOW_NAME, LoginAttempt, LoginFlow, LoginRegistry, OpenAiLogin};
pub use resolution::{DECISIONS_FORMAT, ProviderSet};
pub use thinking::{ThinkingStyle, ThinkingValue, select_level};
pub use types::{
    FinishReason, ImagePart, ModelCapabilities, ModelEntry, ModelMessage, ModelReference,
    ModelRequest, ModelResponse, ModelStreamEvent, ReasoningBlock, ResponseFormat, ToolCall,
    ToolDefinition, Usage,
};
