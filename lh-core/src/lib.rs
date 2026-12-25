#[cfg(all(feature = "sandbox", not(target_os = "linux")))]
compile_error!("the sandbox feature is supported on Linux only (requires KVM)");

rust_i18n::i18n!("locales");

pub(crate) mod agents;
pub mod bootstrap;
pub(crate) mod compaction;
pub(crate) mod configuration;
pub(crate) mod deep_research;
pub(crate) mod dynamic_workflows;
pub(crate) mod entry_tree;
pub(crate) mod extension_trust;
pub(crate) mod extensions;
pub(crate) mod input_admission;
pub(crate) mod lua;
pub(crate) mod mcp;
pub(crate) mod project_memory;
pub(crate) mod project_state;
pub(crate) mod prompts;
pub(crate) mod provider;
pub(crate) mod request_construction;
#[cfg(feature = "sandbox")]
pub(crate) mod sandbox;
pub(crate) mod session;
pub(crate) mod session_debug_log;
pub(crate) mod session_events;
pub(crate) mod session_plan;
pub(crate) mod skills;
pub(crate) mod store;
pub(crate) mod tools;

pub mod api {
    pub mod agents {
        pub use crate::agents::keys::{
            SubagentsDefaultEffortKey, SubagentsDefaultModelKey, SubagentsEffortsExploreKey,
            SubagentsEffortsGeneralKey, SubagentsGeneralEnabledKey, SubagentsModelsExploreKey,
            SubagentsModelsGeneralKey,
        };
        pub use crate::agents::{
            AgentsError, CatalogEntry, ChildCancelScope, ChildInspection, ChildToolCallSnapshot,
            SubtaskReport, catalog_entries, configured_model, payload_subtask_report,
            render_subtask_report,
        };
    }

    pub mod config {
        pub use crate::configuration::{
            Configuration, ConfigurationError, ConfigurationKey, ConfigurationWriter, FamilyField,
            KeyEntry, KeyFamily, SharedConfiguration, WriteScope,
        };
    }

    pub mod deep_research {
        pub use crate::deep_research::{
            CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification,
            DeepResearchDefaultDepthKey, DeepResearchEffortKey, DeepResearchError,
            DeepResearchFetchToolsKey, DeepResearchLaunch, DeepResearchListing,
            DeepResearchModelKey, DeepResearchOutcome, DeepResearchParallelKey,
            DeepResearchRunRecord, DeepResearchSearchToolsKey, DeepResearchToolSelection,
            DeepResearchUsageRecorder, DepthProfile, FetchResponse, GapRecord, GapStatus,
            PassageId, PassageRecord, ReportSection, RetainedPassage, SearchHit, SearchResponse,
            SourceKind, SourceRecord, SourceStatus, StructuredReport, VerificationReport,
        };
        pub use crate::session_events::{
            DeepResearchDepth, DeepResearchRunId, DeepResearchRunState, DeepResearchSummary,
        };
    }

    pub mod dynamic_workflows {
        pub use crate::dynamic_workflows::{
            DynamicWorkflowFile, DynamicWorkflowOrigin, DynamicWorkflowOutcome, DynamicWorkflowRun,
            DynamicWorkflowsDefaultEffortKey, DynamicWorkflowsDefaultModelKey,
            DynamicWorkflowsError, discover as discover_dynamic_workflows,
            ensure_trusted as ensure_dynamic_workflow_trusted,
            read_source as read_dynamic_workflow_source,
        };
        pub use crate::session_events::{
            DynamicWorkflowRunId, DynamicWorkflowRunState, DynamicWorkflowSummary,
        };
    }

    pub mod extensions {
        pub use crate::extensions::manifest::{
            Manifest as ExtensionManifest, ManifestError as ExtensionManifestError, TrustRecord,
            TrustStore, discovery::SourceKind as ExtensionSourceKind,
            parse as parse_extension_manifest,
        };
        pub use crate::extensions::{
            ConfigKeyDecl, ConfigValidationIssue, CopyResult, ExtensionActivationSource,
            ExtensionError, ExtensionStateError, ExtensionStateRecord, ExtensionStateStore,
            FailClosedTrust, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
            InstallSourceKind, InstallStore, ListedExtension, LoadedExtension, LoadedExtensions,
            ScaffoldFile, ScaffoldPlan, ScriptedExtension, SecretDecl, StarterExtensionSpec,
            SyncEntry, TrustDecider, VerifyReport,
            capability::{
                CatalogReaderRegistration, CommandRegistration, HookKind, ToolRegistration,
                default_secret_env_var, extension_secret_provider_id,
            },
            extension_config_key_name,
            lua::EffectHandler,
            validate_config_field_value, validate_extension_config,
        };
    }

    pub mod mcp {
        pub use crate::mcp::{
            CachedServerCatalog, INHERITED_IDLE_TIMEOUT_SECS, McpCallContext, McpCallTool,
            McpCatalogCache, McpClientManager, McpError, McpRunTool, McpSearchTool,
            McpServerConfig, McpServerSecrets, McpServerStore, McpServerSummary, McpToolCallResult,
            McpToolDescriptor, McpTransportKind, SecretsOfRemovedServer, UnavailableServer,
            parse_mcp_json_servers, validate_server_name,
        };
    }

    pub mod models {
        pub use crate::provider::keys::{ModelKey, ProtocolKey, ThinkingKey};
        pub use crate::provider::{
            AuthEntry, CatalogFetcher, CatalogReader, CatalogStore, Credential, CredentialStore,
            DecisionChoice, DecisionModel, DecisionProvider, DecisionRequest, DecisionResponse,
            DeclaredProvider, Endpoints, FinishReason, ImagePart, LoginAttempt, LoginFlow,
            LoginRegistry, LoginTokens, ModelCapabilities, ModelEntry, ModelMessage,
            ModelProtocolOverride, ModelProtocolStore, ModelReference, ModelRequest, ModelResponse,
            ModelStreamEvent, OpenAiLogin, ProtocolStoreError, Provider, ProviderDeclaration,
            ProviderError, ProviderErrorKind, ProviderFactory, ProviderSet, ReaderRegistry,
            ReasoningBlock, ResolvedProvider, ResponseFormat, Secret, ThinkingStyle, ThinkingValue,
            ToolCall, ToolDefinition, Usage, WireProtocol, auth_headers, infer_thinking,
            network_failure_reason, resolve_credential, select_level,
        };
    }

    pub mod project_state {
        pub use crate::project_state::{
            ProjectStatePaths, StagingDirectory, StateError, UserStateRoots, ensure_state_tree,
            global_themes_directory, is_read_only_project_path, migrate_user_state_if_needed,
            move_file_or_copy, project_extensions_directory, project_state_paths,
            project_themes_directory, read_only_project_themes_directory, resolve_user_state_roots,
            resolve_workspace_root, sandbox_cache_directory, session_directory,
            session_output_directory, sessions_directory, user_crash_log_path, user_data_directory,
            user_exports_directory, user_extensions_directory, user_staging_directory,
            user_state_roots, workspace_key, write_atomic,
        };
    }

    #[cfg(feature = "sandbox")]
    pub mod sandbox {
        pub use crate::sandbox::{
            AccessRange, SandboxError, SandboxProgress, SandboxProgressStage, SandboxSetupReport,
            keys::DEFAULT_IMAGE as DEFAULT_SANDBOX_IMAGE, keys::SandboxImageKey, kvm_accessible,
            setup_sandbox,
        };
    }

    pub mod session {
        pub use crate::compaction::{MaskPlan, plan_branch_mask};
        pub use crate::entry_tree::{
            EntryKind, EntryOrdinal, EntryTreeError, MessageEntry, PartialAssistantPayload,
            payload_partial_assistant,
        };
        pub use crate::input_admission::InputAdmissionError;
        pub use crate::request_construction::{
            ContextReport, ContextSection, ContextSectionKind, ContextUsage,
            RequestConstructionError, UsageBaseline,
        };
        pub use crate::session::{
            EntryPayload, KindTotals, ReadOnlySession, SessionError, SessionListing,
            SessionMetadata, SessionOwnership, SessionOwnershipError, UsageTotals, decode_entry,
            session_notice,
            turn_loop::{
                CompactionOutcome, CompletedTurn, DynamicWorkflowRequest, ExtensionRequest,
                Interrupt, NativeDelegation, SessionCapabilities, SessionRunner, SideAnswer,
                SubmitHandle, SubtaskOutcome, SubtaskRequest, TurnLoopError,
            },
        };
        pub use crate::session_debug_log::{DebugLogMaxBytesKey, DebugLogMaxFilesKey};
        pub use crate::session_events::{
            ChildAccess, ChildDisposition, ChildSummary, EventSink, NullEventSink, RequestKind,
            SessionEvent, SessionNotice, StopReason, TaskDisposition, TaskId, TaskState,
            TaskSummary, ToolOutcome, ToolProgress,
        };
        pub use crate::session_plan::{
            PlanEntry, PlanEntryPriority, PlanEntryStatus, SessionPlanError,
        };
    }

    pub mod skills {
        pub use crate::skills::{
            SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary,
        };
    }

    pub mod storage {
        pub use crate::configuration::{
            StorageMaxProjectBytesKey, StorageMaxSessionAgeDaysKey,
            StorageMaxSessionsPerProjectKey, resolve_storage_policy,
        };
        pub use crate::store::{
            BoundedSpool, BoundedWriteSummary, CacheStorageStatus, DatabaseError,
            MAX_BASH_SPOOL_BYTES, ProjectLimits, ProjectStorageStatus, PruneOptions, PruneReport,
            SessionDatabase, SessionId, SpoolCap, StoragePolicy, StorageStatus, StoredProject,
            StoredResearchRun, StoredResearchRuns, TimestampMs, maybe_run_throttled_gc,
            prune_storage, storage_status, stored_projects, stored_research_runs,
        };
    }

    pub mod tools {
        pub use crate::session_events::ToolRole;
        pub use crate::tools::tasks::{BackgroundTaskError, TaskQuery, TaskRecord};
        pub use crate::tools::{
            Action, Answer, AnswerError, Answerer, ApplyEffortKey, ApplyModelKey, ApprovalError,
            ApprovalMode, ApprovalModeKey, ApprovalPrompt, AskTool, BashTool, ChildReport,
            CommandAction, DecisionReviewer, DynamicWorkflowFanoutAction,
            DynamicWorkflowScriptAction, EditMode, EditModeKey, EffectOutcome, EgressAction,
            ExecutionLocation, ExecutionOutcome, FailClosedReviewer, GrantColumns, GrantId,
            GrantKey, GrantKind, GrantRecord, GrantRow, GrantScope, McpToolCallAction,
            MemoryWriteAction, MemoryWriteKind, ModelReviewer, OutputFileError, PathReadAction,
            PathWriteAction, PathWriteKind, PlatformShellError, ProjectGrantError,
            ProjectGrantStore, QuestionAnswer, QuestionAsker, QuestionError, QuestionItem,
            QuestionOption, QuestionPrompt, ReviewError, ReviewRequest, Reviewer,
            ReviewerEffortKey, ReviewerModelKey, SessionGrants, StoredGrantScope,
            SubagentSpawnAction, SubagentWriteAction, TaskReport, Termination, Tool,
            ToolCallContext, ToolPolicy, ToolRegistry, ToolResult, UnavailableAnswerer,
            UnavailableAsker, Verdict, VerdictKind, WebRequest, program_command_line,
            verify_platform_shell,
        };
    }
}
