#[cfg(all(feature = "sandbox", not(target_os = "linux")))]
compile_error!("the sandbox feature is supported on Linux only (requires KVM)");

rust_i18n::i18n!("locales");

pub(crate) mod agents;
pub mod bootstrap;
pub(crate) mod compaction;
pub(crate) mod configuration;
pub(crate) mod cpu_profile;
pub(crate) mod diagnostics;
pub(crate) mod dynamic_workflows;
pub(crate) mod entry_tree;
pub(crate) mod extension_trust;
pub(crate) mod extensions;
pub(crate) mod input_admission;
pub(crate) mod log_database;
pub(crate) mod lua;
pub(crate) mod mcp;
pub(crate) mod project_state;
pub(crate) mod prompts;
pub(crate) mod provider;
pub(crate) mod request_construction;
#[cfg(feature = "sandbox")]
pub(crate) mod sandbox;
pub(crate) mod session;
pub(crate) mod session_events;
pub(crate) mod session_goal;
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
            IgnoredReason, IgnoredSetting, KeyEntry, KeyFamily, SharedConfiguration, WriteScope,
        };
    }

    pub mod cpu_profile {
        pub use crate::cpu_profile::{
            CpuProfileError, CpuProfileOutcome, DEFAULT_CPU_PROFILE_SECONDS,
            LONGEST_CPU_PROFILE_SECONDS, SavedCpuProfile, cpu_profile_outcome, finish_cpu_profile,
            start_cpu_profile,
        };
    }

    pub mod diagnostics {
        pub use crate::diagnostics::{Operation, record_operation, record_program_ready};
        pub use crate::log_database::{LogRecording, RecordedProgram, start_log_recording};
    }

    pub mod dynamic_workflows {
        pub use crate::dynamic_workflows::{
            AgentFailure, DynamicWorkflowAgent, DynamicWorkflowFile, DynamicWorkflowOrigin,
            DynamicWorkflowOutcome, DynamicWorkflowPhase, DynamicWorkflowRun,
            DynamicWorkflowRunDetails, DynamicWorkflowRunOverview,
            DynamicWorkflowsDefaultEffortKey, DynamicWorkflowsDefaultModelKey,
            DynamicWorkflowsError, UltracodeKeywordKey, discover as discover_dynamic_workflows,
            ensure_trusted as ensure_dynamic_workflow_trusted,
            read_source as read_dynamic_workflow_source,
            save_script as save_dynamic_workflow_script,
            script_description as dynamic_workflow_description, ultracode_words,
            with_description as with_dynamic_workflow_description,
        };
        pub use crate::session_events::{
            DynamicWorkflowAgentState, DynamicWorkflowAgentSummary, DynamicWorkflowRunId,
            DynamicWorkflowRunState, DynamicWorkflowSummary,
        };
    }

    pub mod extensions {
        pub use crate::extensions::manifest::{
            Manifest as ExtensionManifest, ManifestError as ExtensionManifestError, TrustRecord,
            TrustStore, discovery::SourceKind as ExtensionSourceKind,
            parse as parse_extension_manifest,
        };
        pub use crate::extensions::{
            ConfigKeyDecl, ConfigValidationIssue, CopyResult, EXTENSIONS_VARIABLE,
            ExtensionActivationSource, ExtensionError, ExtensionStateError, ExtensionStateRecord,
            ExtensionStateStore, FailClosedTrust, GitSource, InstallError, InstallRecord,
            InstallScope, InstallSource, InstallSourceKind, InstallStore, InstalledExtension,
            ListedExtension, LoadedExtension, LoadedExtensions, PROVIDERS_VARIABLE, ScaffoldFile,
            ScaffoldPlan, ScriptedExtension, SecretDecl, StarterExtensionSpec, SyncEntry,
            SyncOutcome, TrustDecider, VerifyReport, WebServiceDecl, WebServiceKeyCheck,
            capability::{
                CatalogReaderRegistration, CommandRegistration, HookKind, ToolRegistration,
                default_secret_env_var, extension_secret_provider_id,
            },
            config_variable, extension_config_key_name,
            lua::EffectHandler,
            validate_config_field_value, validate_extension_config,
        };
    }

    pub mod mcp {
        pub use crate::mcp::{
            CachedServerCatalog, INHERITED_IDLE_TIMEOUT_SECS, McpCallContext, McpCatalogCache,
            McpClientManager, McpError, McpServerConfig, McpServerImport, McpServerSecrets,
            McpServerStore, McpServerSummary, McpToolCallResult, McpToolDescriptor,
            McpTransportKind, RenamedServer, SecretsOfRemovedServer, UnavailableServer,
            parse_mcp_json_servers, validate_server_name,
        };
    }

    pub mod models {
        pub use crate::provider::keys::{ModelKey, ProtocolKey, ThinkingKey};
        pub use crate::provider::{
            AuthEntry, CatalogFetcher, CatalogReader, CatalogStore, CompatibleService, Credential,
            CredentialStore, DecisionChoice, DecisionModel, DecisionProvider, DecisionRequest,
            DecisionResponse, DeclaredProvider, Endpoints, FORMATS_OF_COMPATIBLE_SERVICES,
            FinishReason, ImagePart, LoginAttempt, LoginFlow, LoginRegistry, LoginTokens,
            ModelCapabilities, ModelEntry, ModelMessage, ModelProtocolOverride, ModelProtocolStore,
            ModelReference, ModelRequest, ModelResponse, ModelStreamEvent, OpenAiLogin,
            ProtocolStoreError, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind,
            ProviderFactory, ProviderSet, ReaderRegistry, ReasoningBlock, RequestPause,
            ResolvedProvider, ResponseFormat, Secret, ThinkingStyle, ThinkingValue, ToolCall,
            ToolDefinition, Usage, WireProtocol, auth_headers, build_http_client, infer_thinking,
            network_failure_reason, resolve_credential, select_level,
        };
    }

    pub mod project_state {
        pub use crate::project_state::{
            ProjectStatePaths, StagingDirectory, StateError, UserStateRoots,
            delete_saved_project_memory, ensure_state_tree, global_themes_directory,
            is_read_only_project_path, migrate_user_state_if_needed, move_file_or_copy,
            project_extensions_directory, project_state_paths, project_themes_directory,
            read_only_project_themes_directory, resolve_user_state_roots, resolve_workspace_root,
            sandbox_cache_directory, session_directory, session_output_directory,
            sessions_directory, user_crash_log_path, user_data_directory, user_exports_directory,
            user_extensions_directory, user_staging_directory, user_state_roots, workspace_key,
            write_atomic,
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
            UserMessage, payload_partial_assistant,
        };
        pub use crate::input_admission::InputAdmissionError;
        pub use crate::request_construction::{
            ContextReport, ContextSection, ContextSectionKind, ContextUsage,
            RequestConstructionError, UsageBaseline,
        };
        pub use crate::session::{
            EntryPayload, KindTotals, ReadOnlySession, SessionError, SessionListing,
            SessionMetadata, SessionOwnership, SessionOwnershipError, SessionProblem, UsageTotals,
            decode_entry, session_notice,
            turn_loop::{
                CompactionOutcome, CompletedTurn, DynamicWorkflowRequest, ExtensionRequest,
                Interrupt, NativeDelegation, SessionCapabilities, SessionRunner, SideAnswer,
                SubmitHandle, SubtaskOutcome, SubtaskRequest, TurnLoopError,
            },
        };
        pub use crate::session_events::{
            ChildAccess, ChildDisposition, ChildSummary, EventSink, NullEventSink, RequestKind,
            SessionEvent, SessionNotice, TaskDisposition, TaskId, TaskState, TaskSummary,
            ToolOutcome, ToolProgress,
        };
        pub use crate::session_goal::{Goal, GoalLimits, GoalStatus, StatedGoalLimits};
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
            MAX_SAVED_OUTPUT_BYTES, ProjectLimits, ProjectStorageStatus, PruneOptions, PruneReport,
            ResearchDirectoryUsage, SessionDatabase, SessionId, SpoolCap, StoragePolicy,
            StorageStatus, StoredProject, StoredResearchRun, StoredResearchRuns, TimestampMs,
            maybe_run_throttled_gc, prune_storage, read_only_research_directories, storage_status,
            stored_projects, stored_research_runs,
        };
    }

    pub mod tools {
        pub use crate::session_events::{ToolImage, ToolRole};
        pub use crate::tools::tasks::{BackgroundTaskError, TaskQuery, TaskRecord};
        pub use crate::tools::{
            Action, Answer, AnswerError, Answerer, ApplyEffortKey, ApplyModelKey, ApprovalError,
            ApprovalMode, ApprovalModeKey, ApprovalPrompt, AskTool, BashTool, ChildReport,
            CommandAction, DecisionReviewer, DynamicWorkflowScriptAction, EditMode, EditModeKey,
            EffectOutcome, EgressAction, ExecutionLocation, ExecutionOutcome, FailClosedReviewer,
            GrantColumns, GrantId, GrantKey, GrantKind, GrantRecord, GrantRow, GrantScope,
            LongCommands, McpToolCallAction, ModelReviewer, OutputFileError, PathReadAction,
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
