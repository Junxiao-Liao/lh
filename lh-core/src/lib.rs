//! Core mechanism for `lh`.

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

// The curated crate edge: the vocabulary a frontend needs. Feature modules are
// pub(crate), so this facade is the only public route to their types; the exact
// minimal subset is fixed when the first frontend lands.
pub use tools::tasks::{BackgroundTaskError, TaskQuery, TaskRecord, is_task_notification};
pub use agents::{
    AgentsError, BUILTIN_BACKEND, BackendName, BackendResolutionError, CatalogEntry,
    DelegationBackend, DelegationCatalog, ExternalEntry, OtherBackendSummary, SubtaskReport,
    all_catalog_entries, catalog_entries, default_backend_name, parent_catalog,
    payload_subtask_report, render_subtask_report, resolve_backend, resolve_named_backend,
};
pub use agents::external::{EXTERNAL_PREFIX, SubagentsBackendKey};
pub use agents::keys::{
    SubagentsDefaultModelKey, SubagentsGeneralEnabledKey, SubagentsMaxConcurrentKey,
    SubagentsModelsExploreKey, SubagentsModelsGeneralKey,
};
pub use extensions::manifest::{TrustRecord, TrustStore};
pub use configuration::{
    Configuration, ConfigurationError, ConfigurationKey, ConfigurationWriter, FamilyField,
    KeyEntry, KeyFamily, SharedConfiguration, WriteScope,
};
pub use entry_tree::{EntryKind, EntryOrdinal, EntryTreeError, MessageEntry};
pub use extensions::{
    ConfigKeyDecl, CopyResult, ExtensionError, FailClosedTrust, GitSource, InstallError,
    InstallRecord, InstallScope, InstallSource, InstallSourceKind, InstallStore, ListedExtension,
    LoadedExtension, LoadedExtensions, ScaffoldFile, ScaffoldPlan, SecretDecl, SyncEntry,
    TrustDecider, VerifyReport,
    capability::{
        CatalogReaderRegistration, CommandRegistration, HookKind, ToolRegistration,
        extension_secret_provider_id,
    },
    extension_config_key_name,
};
pub use input_admission::InputAdmissionError;
pub use project_state::{
    StateError, ensure_state_tree, resolve_workspace_root, sandbox_cache_directory,
    sessions_directory,
};
pub use provider::keys::{ModelKey, ThinkingKey};
pub use provider::{
    AuthEntry, CatalogFetcher, CatalogReader, CatalogStore, Credential, CredentialStore,
    DecisionChoice, DecisionModel, DecisionProvider, DecisionRequest, DecisionResponse,
    DeclaredProvider, Endpoints, FinishReason, ImagePart, LoginAttempt, LoginFlow, LoginRegistry,
    LoginTokens, ModelCapabilities, ModelEntry, ModelMessage, ModelReference, ModelRequest,
    ModelResponse, ModelStreamEvent, OpenAiLogin, Provider, ProviderDeclaration, ProviderError,
    ProviderErrorKind, ProviderFactory, ProviderSet, ReaderRegistry, ReasoningBlock,
    ResolvedProvider, ResponseFormat, Secret, ThinkingStyle, ThinkingValue, ToolCall,
    ToolDefinition, Usage, api_key_env_var, auth_headers, resolve_credential,
};
pub use request_construction::{
    ContextReport, ContextSection, ContextSectionKind, RequestConstructionError, UsageBaseline,
};
pub use research::{
    CitationRef, CitationVerdictKind, CitedClaim, ClaimVerification, DepthProfile, FetchResponse,
    GapRecord, GapStatus, PassageId, PassageRecord, ReportSection, ResearchDefaultDepthKey,
    ResearchError, ResearchFetchToolsKey, ResearchLaunch, ResearchListing, ResearchModelKey,
    ResearchOutcome, ResearchParallelKey, ResearchRunRecord, ResearchSearchToolsKey,
    ResearchUsageRecorder, RetainedPassage, SearchHit, SearchResponse, SourceKind, SourceRecord,
    SourceStatus, StructuredReport, VerificationReport,
};
#[cfg(feature = "sandbox")]
pub use sandbox::AccessRange;
pub use session::{
    KindTotals, ReadOnlySession, SessionError, SessionListing, SessionMetadata, SessionOwnership,
    UsageTotals,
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
    WorkflowsDefaultModelKey, WorkflowsError, discover as discover_workflows,
    ensure_trusted as ensure_workflow_trusted, read_source as read_workflow_source,
};
pub use tools::{
    Action, Answer, AnswerError, Answerer, ApplyModelKey, ApprovalError, ApprovalMode,
    ApprovalModeKey, ApprovalPrompt, AskTool, AutoStudy, AutoStudyError, AutoStudyStore, BashTool,
    ChildReport, CommandAction,
    DecisionReviewer, EditMode,
    EditModeKey, EffectOutcome, EgressAction, ExecutionLocation, ExecutionOutcome,
    FailClosedReviewer, GrantColumns, GrantId, GrantKind, GrantRecord, GrantRow, GrantScope,
    ExternalPermissionAction, MemoryWriteAction, ModelReviewer, OutputFileError, PathReadAction,
    PathWriteAction, PlatformShellError, ProjectGrantError, ProjectGrantStore, QuestionAnswer,
    QuestionAsker, QuestionError, QuestionOption, QuestionPrompt, ReviewError,
    ReviewRequest, Reviewer, ReviewerEffortKey, ReviewerModelKey, SessionGrants, StoredGrantScope,
    SubagentSpawnAction, SubagentWriteAction, TaskReport, Termination, Tool, ToolCallContext,
    ToolPolicy, ToolRegistry, ToolResult, ToolRole, UnavailableAnswerer, UnavailableAsker, Verdict,
    VerdictKind, WorkflowFanoutAction, WorkflowScriptAction, verify_platform_shell,
};

// Test-only access to feature internals. Not part of the frontend vocabulary.
#[doc(hidden)]
pub mod testing {
    pub mod agents {
        pub use crate::agents::*;
    }
    pub mod background_tasks {
        pub use crate::tools::tasks::*;
    }
    pub mod compaction {
        pub use crate::compaction::*;
    }
    pub mod configuration {
        pub use crate::configuration::*;
    }
    pub mod entry_tree {
        pub use crate::entry_tree::*;
    }
    pub mod extensions {
        pub use crate::extensions::*;
    }
    pub mod input_admission {
        pub use crate::input_admission::*;
    }
    pub mod project_memory {
        pub use crate::project_memory::*;
    }
    pub mod project_state {
        pub use crate::project_state::*;
    }
    pub mod provider {
        pub use crate::provider::*;
    }
    pub mod request_construction {
        pub use crate::request_construction::*;
    }
    pub mod research {
        pub use crate::research::*;
    }
    #[cfg(feature = "sandbox")]
    pub mod sandbox {
        pub use crate::sandbox::*;
    }
    pub mod session {
        pub use crate::session::*;
        pub mod children {
            pub use crate::session::children::*;
        }
    }
    pub mod session_events {
        pub use crate::session_events::*;
    }
    pub mod session_debug_log {
        pub use crate::session_debug_log::*;
    }
    pub mod session_plan {
        pub use crate::session_plan::*;
    }
    pub mod skills {
        pub use crate::skills::*;
    }
    pub mod store {
        pub use crate::store::*;
    }
    pub mod tools {
        pub use crate::tools::*;
    }
    pub mod workflows {
        pub use crate::workflows::*;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        configuration::ConfigurationError,
        entry_tree::{EntryOrdinal, EntryTreeError},
        input_admission::{AdmissionSeq, InputAdmissionError},
        project_state::StateError,
        provider::ProviderError,
        request_construction::RequestConstructionError,
        session::{
            SessionError,
            turn_loop::{ContextSeq, LiveContextError, TurnLoopError},
        },
        store::DatabaseError,
        tools::{OutputFileError, approval::ApprovalError},
    };

    #[test]
    fn catalog_messages_render_the_previous_text() {
        assert_eq!(
            StateError::NotADirectory {
                path: PathBuf::from("/work")
            }
            .to_string(),
            "expected a directory at /work"
        );
        assert_eq!(
            DatabaseError::InvalidPayload.to_string(),
            "record payload must be valid JSON"
        );
        assert_eq!(
            EntryTreeError::UnknownEntry {
                ordinal: EntryOrdinal(3)
            }
            .to_string(),
            "transcript entry 3 does not exist"
        );
        assert_eq!(
            TurnLoopError::EmptyInput.to_string(),
            "submitted input must not be empty"
        );
        assert_eq!(
            RequestConstructionError::InvalidTranscript {
                ordinal: EntryOrdinal(7)
            }
            .to_string(),
            "transcript entry 7 is missing or carries a payload invalid for its kind"
        );
        assert_eq!(
            TurnLoopError::Interrupted.to_string(),
            "turn interrupted by the user; the session can resume"
        );
        assert_eq!(
            SessionError::InvalidTitle.to_string(),
            "invalid session title: titles must not be empty"
        );
        assert_eq!(
            DatabaseError::InvalidId("bad id".into()).to_string(),
            "invalid record id \"bad id\": expected 1\u{2013}128 ASCII letters, digits, hyphens or underscores"
        );
        assert_eq!(
            SessionError::SessionMismatch {
                path: PathBuf::from("/work/a.db"),
                expected: "a".into(),
                found: "b".into(),
            }
            .to_string(),
            "open /work/a.db: expected session \"a\", found \"b\""
        );
        assert_eq!(
            ProviderError::new("boom").to_string(),
            "provider failed: boom"
        );
        assert_eq!(
            InputAdmissionError::InputNotPending {
                sequence: AdmissionSeq(4)
            }
            .to_string(),
            "admitted input 4 is not pending: unknown or already delivered"
        );
        assert_eq!(
            LiveContextError::ContextNotOpen {
                sequence: ContextSeq(5)
            }
            .to_string(),
            "live context 5 is not open: unknown or already completed"
        );
        assert_eq!(
            OutputFileError::InvalidOutputPath("../outside".into()).to_string(),
            "invalid output path \"../outside\": expected a normalized relative path with slash separators and no NUL bytes"
        );
        assert_eq!(
            ApprovalError::UnknownEntry {
                ordinal: EntryOrdinal(9)
            }
            .to_string(),
            "transcript entry 9 does not exist"
        );
        assert_eq!(
            ConfigurationError::UnknownKey {
                key: "approval.timeout".into()
            }
            .to_string(),
            "unknown configuration key approval.timeout"
        );
    }

    #[test]
    fn every_catalog_key_resolves() {
        use rust_i18n::t;

        for line in include_str!("../locales/en.toml").lines() {
            let Some(rest) = line.strip_prefix('"') else {
                continue;
            };
            let Some(key) = rest.split('"').next() else {
                continue;
            };
            assert_ne!(&*t!(key), key, "catalog key {key} does not resolve");
        }
    }
}
