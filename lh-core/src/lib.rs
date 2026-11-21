//! Core mechanism for `lh`.

rust_i18n::i18n!("locales");

pub mod bootstrap;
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
#[cfg(feature = "sandbox")]
pub(crate) mod sandbox;
pub(crate) mod session;
pub(crate) mod session_events;
pub(crate) mod session_plan;
pub(crate) mod store;
pub(crate) mod tools;

// The curated crate edge: the vocabulary a frontend needs. Feature modules are
// pub(crate), so this facade is the only public route to their types; the exact
// minimal subset is fixed when the first frontend lands.
pub use tools::tasks::{BackgroundTaskError, TaskQuery, TaskRecord, is_task_notification};
pub use configuration::{
    Configuration, ConfigurationError, ConfigurationKey, ConfigurationWriter, KeyEntry,
    SharedConfiguration, WriteScope,
};
pub use entry_tree::{EntryKind, EntryOrdinal, EntryTreeError, MessageEntry};
pub use extensions::{
    ExtensionError, FailClosedTrust, LoadedExtension, LoadedExtensions, TrustDecider,
    capability::{CatalogReaderRegistration, CommandRegistration, HookKind, ToolRegistration},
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
    DeclaredProvider, Endpoints, ImagePart, LoginAttempt, LoginTokens, ModelCapabilities,
    ModelEntry, ModelMessage, ModelReference, ModelRequest, ModelResponse, ModelStreamEvent,
    OpenAiLogin, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind, ProviderSet,
    ReaderRegistry, Secret, ThinkingStyle, ThinkingValue, ToolCall, ToolDefinition, Usage,
};
pub use request_construction::{
    ContextReport, ContextSection, ContextSectionKind, RequestConstructionError, UsageBaseline,
};
#[cfg(feature = "sandbox")]
pub use sandbox::AccessRange;
pub use session::{
    KindTotals, SessionError, SessionListing, SessionMetadata, SessionOwnership, UsageTotals,
    turn_loop::{
        CompactionOutcome, CompletedTurn, ExtensionRequest, Interrupt, SessionCapabilities,
        SessionRunner, SideAnswer, SubmitHandle, TurnLoopError,
    },
};
pub use session_events::{
    EventSink, NullEventSink, RequestKind, SessionEvent, TaskDisposition, TaskId, TaskState,
    TaskSummary, ToolOutcome, ToolProgress,
};
pub use session_plan::{PlanEntry, PlanEntryPriority, PlanEntryStatus, SessionPlanError};
pub use store::{DatabaseError, SessionDatabase, SessionId, TimestampMs};
pub use tools::{
    Action, Answer, AnswerError, Answerer, ApplyModelKey, ApprovalError, ApprovalMode,
    ApprovalModeKey, ApprovalPrompt, AutoStudy, AutoStudyKey, BashTool, CommandAction,
    DecisionReviewer, EditMode,
    EditModeKey, EffectOutcome, EgressAction, ExecutionLocation, ExecutionOutcome,
    FailClosedReviewer, GrantColumns, GrantId, GrantKind, GrantRecord, GrantRow, GrantScope,
    MemoryWriteAction, ModelReviewer, OutputFileError, PathReadAction, PathWriteAction,
    ProjectGrantError, ProjectGrantStore, ReviewError, ReviewRequest, Reviewer, ReviewerEffortKey,
    ReviewerModelKey, SessionGrants, StoredGrantScope, TaskReport, Termination, Tool, ToolCallContext,
    ToolRegistry, ToolResult, UnavailableAnswerer, Verdict, VerdictKind,
};

// Test-only access to feature internals. Not part of the frontend vocabulary.
#[doc(hidden)]
pub mod testing {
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
    #[cfg(feature = "sandbox")]
    pub mod sandbox {
        pub use crate::sandbox::*;
    }
    pub mod session {
        pub use crate::session::*;
    }
    pub mod session_events {
        pub use crate::session_events::*;
    }
    pub mod session_plan {
        pub use crate::session_plan::*;
    }
    pub mod store {
        pub use crate::store::*;
    }
    pub mod tools {
        pub use crate::tools::*;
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
