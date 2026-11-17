use std::{
    path::PathBuf,
    sync::{Arc, RwLock, atomic::AtomicBool},
};

use crate::{
    entry_tree::EntryTree,
    extensions::{LoadedExtensions, TrustDecider},
    input_admission::InputAdmission,
    provider::Provider,
    session::{Session, SessionOwnership},
    session_events::EventSink,
    session_plan::{PlanWriter, SessionPlan},
    store::SessionDatabase,
    tools::{
        Answerer, ApprovalGate, OutputRecorder, PlanTool, ProjectGrantStore, Reviewer, ToolRegistry,
    },
};

use super::{context::LiveContexts, plan_updates::PlanUpdates};

/// How the frontend asks the composition root to load extensions: the user
/// home, explicit development paths and the one-time project trust decider.
pub struct ExtensionRequest {
    pub home: PathBuf,
    pub explicit_paths: Vec<PathBuf>,
    pub trust: Arc<dyn TrustDecider>,
}

/// The model, deciders and tools the frontend hands the composition root.
pub struct SessionCapabilities {
    pub provider: Arc<dyn Provider>,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub tools: ToolRegistry,
    pub extensions: Option<ExtensionRequest>,
    pub events: Arc<dyn EventSink>,
    pub model: String,
    pub thinking: f64,
}

/// The per-session capability bundle. The composition root assembles it once;
/// the turn-loop orchestrator borrows it and never constructs stores or
/// installs deciders itself.
pub struct SessionEngine {
    pub(super) session: Session,
    pub(super) database: SessionDatabase,
    pub(super) entry_tree: EntryTree,
    pub(super) input_admission: InputAdmission,
    pub(super) live_contexts: LiveContexts,
    pub(super) output_recorder: OutputRecorder,
    pub(super) plan: SessionPlan,
    pub(super) plan_writer: Arc<dyn PlanWriter>,
    pub(super) ownership: Arc<SessionOwnership>,
    pub(super) provider: Arc<dyn Provider>,
    pub(super) model: Arc<RwLock<String>>,
    pub(super) thinking: f64,
    pub(super) tools: ToolRegistry,
    pub(super) approval: ApprovalGate,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) interrupt_state: Arc<AtomicBool>,
    pub(super) extensions: LoadedExtensions,
    pub(super) workspace_root: PathBuf,
    pub(super) session_id: String,
    pub(super) session_started: AtomicBool,
}

impl SessionEngine {
    pub(crate) fn assemble(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        interrupt_state: Arc<AtomicBool>,
    ) -> Self {
        let SessionCapabilities {
            provider,
            reviewer,
            answerer,
            mut tools,
            extensions: _,
            events,
            model,
            thinking,
        } = capabilities;
        let session_id = database.id().as_str().to_owned();
        let plan = SessionPlan::new(&database);
        let plan_writer: Arc<dyn PlanWriter> = Arc::new(PlanUpdates::new(
            plan.clone(),
            Arc::clone(&events),
        ));
        // The plan tool is parent-only: a child assembly omits this
        // registration, and a child's own store holds no parent plan.
        tools.register(Arc::new(PlanTool::new(Arc::clone(&plan_writer))));
        Self {
            session: Session::new(&database),
            database: database.clone(),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            plan,
            plan_writer,
            approval: ApprovalGate::new(&workspace_root, &database, project_grants)
                .with_reviewer(reviewer)
                .with_answerer(answerer),
            ownership,
            provider,
            model: Arc::new(RwLock::new(model)),
            thinking,
            tools,
            events,
            interrupt_state,
            extensions,
            workspace_root,
            session_id,
            session_started: AtomicBool::new(false),
        }
    }
}
