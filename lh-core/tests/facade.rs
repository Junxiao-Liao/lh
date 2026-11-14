//! Pins the curated public facade. This file compiles only if every item a
//! frontend needs is reachable from the crate root (or `bootstrap`) without
//! touching a `pub(crate)` feature module. Tightening or widening the facade
//! means updating this list.

#[allow(unused_imports)]
use lh_core::bootstrap::{
    ProjectDatabase, UserDatabase, open_interactive_configuration, open_project_database,
    open_project_grants, open_runner, open_session, open_user_database,
};
#[allow(unused_imports)]
use lh_core::{
    Answerer, ApprovalError, BashTool, CompletedTurn, Configuration, ConfigurationEditor,
    ConfigurationError, ConfigurationKey, DatabaseError, EffectOutcome, EntryKind, EntryOrdinal,
    EntryTreeError, ExecutionOutcome, InputAdmissionError, Interrupt, KeyEntry, MessageEntry,
    ModelMessage, ModelReference, ModelRequest, ModelResponse, OutputFileError, Provider,
    ProviderError, RequestConstructionError, Reviewer, ScopeChoice, SessionCapabilities,
    SessionDatabase, SessionError, SessionId, SessionOwnership, SessionRunner, StateError,
    SubmitHandle, Termination, TimestampMs, Tool, ToolCall, ToolCallContext, ToolRegistry,
    ToolResult, TurnLoopError, WriteScope, ensure_state_tree, resolve_workspace_root,
    sessions_directory,
};

#[test]
fn the_facade_is_public() {}
