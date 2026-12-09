#[cfg(all(feature = "sandbox", not(target_os = "linux")))]
compile_error!("the sandbox feature is supported on Linux only (requires KVM)");

rust_i18n::i18n!("locales");

pub mod bootstrap;
pub(crate) mod agents;
pub(crate) mod compaction;
pub(crate) mod configuration;
pub(crate) mod entry_tree;
pub(crate) mod extensions;
pub(crate) mod input_admission;
pub(crate) mod lua;
pub(crate) mod project_memory;
pub(crate) mod project_state;
pub(crate) mod provider;
pub(crate) mod request_construction;
pub(crate) mod research;
#[cfg(feature = "sandbox")]
pub(crate) mod sandbox;
pub(crate) mod session;
pub(crate) mod session_debug_log;
pub(crate) mod session_events;
pub(crate) mod session_plan;
pub(crate) mod skills;
pub(crate) mod store;
pub(crate) mod tools;
pub(crate) mod workflows;

pub use tools::tasks::{BackgroundTaskError, TaskQuery, TaskRecord, is_task_notification};
pub use agents::{
    AgentsError, BUILTIN_BACKEND, BackendName, BackendResolutionError, CatalogEntry,
    DelegationBackend, DelegationCatalog, ExternalEntry, OtherBackendSummary, SubtaskReport,
    all_catalog_entries, all_external_entries, catalog_entries, configured_effort,
    configured_model, default_backend_name, parent_catalog, payload_subtask_report,
    render_subtask_report, resolve_backend, resolve_named_backend,
};
pub use agents::external::{EXTERNAL_PREFIX, SubagentsBackendKey};
pub use agents::keys::{
    SubagentsDefaultEffortKey, SubagentsDefaultModelKey, SubagentsEffortsExploreKey,
    SubagentsEffortsGeneralKey, SubagentsGeneralEnabledKey, SubagentsModelsExploreKey,
    SubagentsModelsGeneralKey,
};
pub use compaction::{MaskPlan, plan_mask};
pub use extensions::manifest::{TrustRecord, TrustStore, discovery::SourceKind as ExtensionSourceKind};
pub use configuration::{
    Configuration, ConfigurationError, ConfigurationKey, ConfigurationWriter, FamilyField,
    KeyEntry, KeyFamily, SharedConfiguration, WriteScope,
};
pub use entry_tree::{EntryKind, EntryOrdinal, EntryTreeError, MessageEntry};
pub use extensions::{
    AcpAgentDeclaration, ConfigKeyDecl, CopyResult, ExtensionError, FailClosedTrust, GitSource,
    InstallError, InstallRecord, InstallScope, InstallSource, InstallSourceKind, InstallStore,
    ListedExtension, LoadedExtension, LoadedExtensions, ScaffoldFile, ScaffoldPlan, StarterExtensionSpec,
    ScriptedExtension, SecretDecl, SyncEntry, TrustDecider, VerifyReport,
    capability::{
        CatalogReaderRegistration, CommandRegistration, HookKind, ToolRegistration,
        default_secret_env_var, extension_secret_provider_id,
    },
    extension_config_key_name,
    lua::EffectHandler,
};
pub use input_admission::InputAdmissionError;
pub use project_state::{
    StateError, ensure_state_tree, resolve_workspace_root, sandbox_cache_directory,
    sessions_directory, user_data_directory,
};
pub use provider::keys::{ModelKey, ProtocolKey, ThinkingKey};
pub use provider::{
    AuthEntry, CatalogFetcher, CatalogReader, CatalogStore, Credential, CredentialStore,
    DecisionChoice, DecisionModel, DecisionProvider, DecisionRequest, DecisionResponse,
    DeclaredProvider, Endpoints, FinishReason, ImagePart, LoginAttempt, LoginFlow, LoginRegistry,
    LoginTokens, ModelCapabilities, ModelEntry, ModelMessage, ModelProtocolOverride,
    ModelProtocolStore, ModelReference, ModelRequest, ModelResponse, ModelStreamEvent, OpenAiLogin,
    ProtocolStoreError, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind,
    ProviderFactory, ProviderSet, ReaderRegistry, ReasoningBlock, ResolvedProvider, ResponseFormat,
    Secret, ThinkingStyle, ThinkingValue, ToolCall, ToolDefinition, Usage, WireProtocol,
    api_key_env_var, auth_headers, infer_thinking, resolve_credential, select_level,
};
pub use request_construction::{
    ContextReport, ContextSection, ContextSectionKind, RequestConstructionError, UsageBaseline,
};
pub use research::{
    CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification, DepthProfile, FetchResponse,
    GapRecord, GapStatus, PassageId, PassageRecord, ReportSection, ResearchDefaultDepthKey,
    ResearchEffortKey, ResearchError, ResearchFetchToolsKey, ResearchLaunch, ResearchListing,
    ResearchModelKey, ResearchOutcome, ResearchParallelKey, ResearchRunRecord,
    ResearchSearchToolsKey,
    ResearchUsageRecorder, RetainedPassage, SearchHit, SearchResponse, SourceKind, SourceRecord,
    SourceStatus, StructuredReport, VerificationReport,
};
#[cfg(feature = "sandbox")]
pub use sandbox::{
    AccessRange, SandboxError, SandboxSetupReport, keys::DEFAULT_IMAGE as DEFAULT_SANDBOX_IMAGE,
    keys::SandboxImageKey, kvm_accessible, setup_sandbox,
};
pub use session::{
    EntryPayload, KindTotals, ReadOnlySession, SessionError, SessionListing, SessionMetadata,
    SessionOwnership, UsageTotals, decode_entry,
    turn_loop::{
        CompactionOutcome, CompletedTurn, ExtensionRequest, Interrupt, SessionCapabilities,
        SessionRunner, SideAnswer, SubmitHandle, SubtaskOutcome, SubtaskRequest, TurnLoopError,
    },
};
pub use session_debug_log::{DebugLogMaxBytesKey, DebugLogMaxFilesKey};
pub use session_events::{
    ChildAccess, ChildDisposition, ChildSummary, EventSink, NullEventSink, RequestKind,
    ResearchDepth, ResearchRunId, ResearchRunState, ResearchSummary, SessionEvent, StopReason,
    TaskDisposition, TaskId, TaskState, TaskSummary, ToolOutcome, ToolProgress, WorkflowRunId,
    WorkflowRunState, WorkflowSummary,
};
pub use session_plan::{PlanEntry, PlanEntryPriority, PlanEntryStatus, SessionPlanError};
pub use skills::{SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary};
pub use store::{DatabaseError, SessionDatabase, SessionId, TimestampMs};
pub use workflows::{
    WorkflowFile, WorkflowOrigin, WorkflowOutcome, WorkflowRun, WorkflowsBackendKey,
    WorkflowsDefaultEffortKey, WorkflowsDefaultModelKey, WorkflowsError,
    discover as discover_workflows, ensure_trusted as ensure_workflow_trusted,
    read_source as read_workflow_source,
};
pub use tools::{
    Action, Answer, AnswerError, Answerer, ApplyEffortKey, ApplyModelKey, ApprovalError,
    ApprovalMode,
    ApprovalModeKey, ApprovalPrompt, AskTool, AutoStudy, AutoStudyError, AutoStudyStore, BashTool,
    ChildReport, CommandAction,
    DecisionReviewer, EditMode,
    EditModeKey, EffectOutcome, EgressAction, ExecutionLocation, ExecutionOutcome,
    FailClosedReviewer, GrantColumns, GrantId, GrantKind, GrantRecord, GrantRow, GrantScope,
    ExternalPermissionAction, MemoryWriteAction, ModelReviewer, OutputFileError, PathReadAction,
    PathWriteAction, PlatformShellError, ProjectGrantError, ProjectGrantStore, QuestionAnswer,
    QuestionAsker, QuestionError, QuestionItem, QuestionOption, QuestionPrompt, ReviewError,
    ReviewRequest, Reviewer, ReviewerEffortKey, ReviewerModelKey, SessionGrants, StoredGrantScope,
    SubagentSpawnAction, SubagentWriteAction, TaskReport, Termination, Tool, ToolCallContext,
    ToolPolicy, ToolRegistry, ToolResult, ToolRole, UnavailableAnswerer, UnavailableAsker, Verdict,
    VerdictKind, WorkflowFanoutAction, WorkflowScriptAction, verify_platform_shell,
};
