use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    entry_tree::EntryTree,
    input_admission::InputAdmission,
    provider::Provider,
    session::{Session, SessionOwnership},
    store::SessionDatabase,
    tools::{Answerer, ApprovalGate, OutputRecorder, ProjectGrantStore, Reviewer, ToolRegistry},
};

use super::context::LiveContexts;

/// The model, deciders and tools the frontend hands the composition root.
pub struct SessionCapabilities {
    pub provider: Arc<dyn Provider>,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub tools: ToolRegistry,
}

/// The per-session capability bundle. The composition root assembles it once;
/// the turn-loop orchestrator borrows it and never constructs stores or
/// installs deciders itself.
pub struct SessionEngine {
    pub(super) session: Session,
    pub(super) entry_tree: EntryTree,
    pub(super) input_admission: InputAdmission,
    pub(super) live_contexts: LiveContexts,
    pub(super) output_recorder: OutputRecorder,
    pub(super) ownership: Arc<SessionOwnership>,
    pub(super) provider: Arc<dyn Provider>,
    pub(super) tools: ToolRegistry,
    pub(super) approval: ApprovalGate,
    pub(super) interrupt_state: Arc<AtomicBool>,
}

impl SessionEngine {
    pub(crate) fn assemble(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
    ) -> Self {
        let SessionCapabilities {
            provider,
            reviewer,
            answerer,
            tools,
        } = capabilities;
        Self {
            session: Session::new(&database),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            approval: ApprovalGate::new(&workspace_root, &database, project_grants)
                .with_reviewer(reviewer)
                .with_answerer(answerer),
            ownership,
            provider,
            tools,
            interrupt_state: Arc::new(AtomicBool::new(false)),
        }
    }
}
