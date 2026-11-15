//! Pins the curated public facade. This file compiles only if every item a
//! frontend needs is reachable from the crate root (or `bootstrap`) without
//! touching a `pub(crate)` feature module. Tightening or widening the facade
//! means updating this list.

#[allow(unused_imports)]
use lh_core::bootstrap::{
    AuthDatabase, ProjectDatabase, UserDatabase, build_catalog_fetcher, build_decision_provider,
    build_openai_login, build_provider, build_provider_set, open_auth_database, open_catalog_store,
    open_credential_store, open_interactive_configuration, open_project_database,
    open_project_grants, open_runner, open_session, open_user_database,
};
#[allow(unused_imports)]
use lh_core::{
    Answerer, ApprovalError, AuthEntry, BashTool, CatalogFetcher, CatalogReader, CatalogStore,
    CompletedTurn, Configuration, ConfigurationEditor, ConfigurationError, ConfigurationKey,
    Credential, CredentialStore, DatabaseError, DecisionChoice, DecisionModel, DecisionProvider,
    DecisionRequest, DecisionResponse, DecisionReviewer, DeclaredProvider, EffectOutcome,
    Endpoints, EntryKind, EntryOrdinal, EntryTreeError, ExecutionOutcome, InputAdmissionError,
    Interrupt, KeyEntry, LoginTokens, MessageEntry, ModelCapabilities, ModelEntry, ModelKey,
    ModelMessage, ModelReference, ModelRequest, ModelResponse, ModelReviewer, OpenAiLogin,
    OutputFileError, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind, ProviderSet,
    ReaderRegistry, RequestConstructionError, Reviewer, ReviewerEffortKey, ReviewerModelKey,
    ScopeChoice, Secret, SessionCapabilities, SessionDatabase, SessionError, SessionId,
    SessionOwnership, SessionRunner, StateError, SubmitHandle, Termination, ThinkingKey,
    ThinkingStyle, ThinkingValue, TimestampMs, Tool, ToolCall, ToolCallContext, ToolDefinition,
    ToolRegistry, ToolResult, TurnLoopError, Usage, WriteScope, ensure_state_tree,
    resolve_workspace_root, sessions_directory,
};

#[test]
fn the_facade_is_public() {}
