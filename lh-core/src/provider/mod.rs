mod bundled;
pub mod catalog;
mod complete;
pub mod credentials;
mod decision;
mod decision_provider;
mod declaration;
mod declared_provider;
mod error;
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
pub use declared_provider::DeclaredProvider;
pub use error::{ProviderError, ProviderErrorKind};
pub use login::{Endpoints, FLOW_NAME, LoginAttempt, OpenAiLogin};
pub use resolution::{DECISIONS_FORMAT, ProviderSet};
pub use thinking::{ThinkingStyle, ThinkingValue, select_level};
pub use types::{
    ImagePart, ModelCapabilities, ModelEntry, ModelMessage, ModelReference, ModelRequest,
    ModelResponse, ToolCall, ToolDefinition, Usage,
};
