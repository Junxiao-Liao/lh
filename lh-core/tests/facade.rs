//! Pins the curated public facade. This file compiles only if every item a
//! frontend needs is reachable from the crate root (or `bootstrap`) without
//! touching a `pub(crate)` feature module. Tightening or widening the facade
//! means updating this list.

#[allow(unused_imports)]
use lh_core::bootstrap::{
    AuthDatabase, ProjectDatabase, UserDatabase, build_catalog_fetcher, build_decision_provider,
    build_openai_login, build_provider, build_provider_set, list_sessions, open_auth_database,
    open_auto_study_store, open_catalog_store, open_credential_store, open_configuration_writer,
    open_project_database, open_project_grants, open_runner, open_session, open_user_database,
};
#[allow(unused_imports)]
use lh_core::{
    Action, Answer, AnswerError, Answerer, ApplyModelKey, ApprovalError, ApprovalPrompt, AuthEntry,
    AutoStudy, AutoStudyError, AutoStudyStore, BUILTIN_BACKEND, BackendName, BackendResolutionError,
    BashTool,
    CatalogEntry, CatalogFetcher, CatalogReader, CatalogStore, CommandAction, CompactionOutcome,
    CompletedTurn, Configuration, ConfigurationError, ConfigurationKey, ConfigurationWriter,
    ContextReport, ContextSection, ContextSectionKind, Credential, CredentialStore,
    DatabaseError, DecisionChoice, DecisionModel, DecisionProvider, DecisionRequest,
    DebugLogMaxBytesKey, DebugLogMaxFilesKey,
    DecisionResponse, DecisionReviewer, DeclaredProvider, DelegationBackend, DelegationCatalog,
    EditMode, EditModeKey, EgressAction, EffectOutcome, Endpoints,
    EntryKind, EntryOrdinal, EntryTreeError, EventSink, ExecutionLocation, ExecutionOutcome,
    ExternalEntry,
    GrantColumns, GrantId, GrantKind, GrantRecord, GrantRow, GrantScope, ImagePart,
    InputAdmissionError, Interrupt, KeyEntry, KindTotals, LoginTokens, MessageEntry,
    ModelCapabilities, ModelEntry, ModelKey, ModelMessage, ModelReference, ModelRequest,
    ModelResponse, ModelStreamEvent, NullEventSink,
    OpenAiLogin, OtherBackendSummary, OutputFileError, PathReadAction, PathWriteAction, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, ProjectGrantError,
    ProjectGrantStore, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind, ProviderSet,
    ReaderRegistry, RequestConstructionError, RequestKind, Reviewer, ReviewerEffortKey,
    ReviewerModelKey, Secret,
    SessionCapabilities, SessionDatabase, SessionError, SessionEvent, SessionGrants, SessionId,
    SessionListing, SessionMetadata, SessionOwnership, SessionPlanError, SessionRunner,
    SharedConfiguration, SideAnswer, StateError, StoredGrantScope, SubagentsBackendKey,
    SubmitHandle, Termination, ThinkingKey, ThinkingStyle, ThinkingValue, TimestampMs, Tool,
    ToolCall, ToolCallContext, ToolDefinition, ToolOutcome, ToolProgress, ToolRegistry, ToolResult,
    TurnLoopError, Usage, UsageBaseline, UsageTotals, Verdict, VerdictKind, WorkflowsBackendKey,
    WriteScope, all_catalog_entries, default_backend_name, ensure_state_tree, parent_catalog,
    resolve_backend, resolve_named_backend, resolve_workspace_root, sessions_directory,
};

#[test]
fn the_facade_is_public() {}
