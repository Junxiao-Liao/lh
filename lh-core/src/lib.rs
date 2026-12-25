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
            SubtaskReport, catalog_entries, configured_effort, configured_model,
            payload_subtask_report, render_subtask_report,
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
            CachedServerCatalog, DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS,
            DEFAULT_SEARCH_LIMIT, INHERITED_IDLE_TIMEOUT_SECS, MAX_IDLE_TIMEOUT_SECS,
            MAX_OUTPUT_BYTES, MAX_SEARCH_LIMIT, MAX_SUB_CALLS_LIMIT, MAX_TIMEOUT_MS,
            MCP_LUA_INSTRUCTION_BUDGET, MCP_LUA_MEMORY_LIMIT, MIN_IDLE_TIMEOUT_SECS,
            McpCallContext, McpCallTool, McpCatalogCache, McpClientManager, McpError, McpRunTool,
            McpSearchTool, McpServerConfig, McpServerSecrets, McpServerStore, McpServerSummary,
            McpToolCallResult, McpToolDescriptor, McpTransportKind, SecretsOfRemovedServer,
            UnavailableServer, parse_mcp_json_servers, search_catalog, validate_server_name,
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
            ToolCall, ToolDefinition, Usage, WireProtocol, api_key_env_var, auth_headers,
            infer_thinking, resolve_credential, select_level,
        };
    }

    pub mod project_state {
        pub use crate::project_state::{
            ProjectStatePaths, StagingDirectory, StateError, UserStateRoots,
            current_user_state_roots, ensure_state_tree, global_themes_directory,
            is_read_only_project_path, migrate_user_state_if_needed, move_dir_or_copy,
            move_file_or_copy, project_extensions_directory, project_state_paths,
            project_themes_directory, read_only_project_themes_directory, resolve_user_state_roots,
            resolve_workspace_root, sandbox_cache_directory, session_directory,
            session_output_directory, session_output_file, session_output_recorded_path,
            sessions_directory, sweep_stale_staging, user_crash_log_path, user_data_directory,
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
        pub use crate::compaction::{MaskPlan, plan_mask};
        pub use crate::entry_tree::{
            EntryKind, EntryOrdinal, EntryTreeError, MessageEntry, PartialAssistantPayload,
            partial_assistant_payload, payload_partial_assistant,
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
            StorageMaxDeepResearchRunsPerProjectKey, StorageMaxProjectBytesKey,
            StorageMaxSessionAgeDaysKey, StorageMaxSessionsPerProjectKey, resolve_storage_policy,
        };
        pub use crate::store::{
            BASH_ROLLING_TAIL_BYTES, BoundedSpool, BoundedWriteSummary, CacheStorageStatus,
            DEFAULT_EXTERNAL_SPOOL_BYTES, DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT,
            DEFAULT_MAX_PROJECT_BYTES, DEFAULT_MAX_SESSION_AGE_DAYS,
            DEFAULT_MAX_SESSIONS_PER_PROJECT, DatabaseError, GC_INTERVAL_MS, MAX_BASH_SPOOL_BYTES,
            MAX_EXTERNAL_SPOOL_BYTES, MAX_PASSAGE_BYTES, MAX_RUN_PASSAGES_BYTES,
            MAX_SESSION_SPOOL_BYTES, MAX_TOOL_REPORT_SPOOL_BYTES, ProjectLimits,
            ProjectStorageStatus, PruneOptions, PruneReport, SessionDatabase, SessionId, SpoolCap,
            StoragePolicy, StorageStatus, StoredProject, TimestampMs, enforce_directory_budget,
            maybe_run_throttled_gc, prune_project, prune_storage, storage_status, stored_projects,
            write_bounded_file,
        };
    }

    pub mod tools {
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
            ToolCallContext, ToolPolicy, ToolRegistry, ToolResult, ToolRole, UnavailableAnswerer,
            UnavailableAsker, Verdict, VerdictKind, program_command_line, verify_platform_shell,
        };
    }
}
