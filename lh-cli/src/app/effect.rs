//! The effect vocabulary: the I/O the pure transitions request. The loop
//! executes each effect against the engine and the core stores.

use lh_core::WriteScope;

use crate::config::GrantEntry;

#[derive(Clone, Debug)]
pub enum Effect {
    Submit { session: String, text: String },
    Interrupt { session: String },
    OpenSession { id: String },
    NewSession,
    CloseSession { id: String },
    WriteConfig { key: String, value: String, scope: WriteScope },
    /// A keybinding or study-pass write: refreshes state without opening the
    /// configuration surface.
    WriteSetting { key: String, value: String, scope: WriteScope },
    DismissAutoStudy,
    LoadMemoryPresence { session: String },
    ResetConfig { key: String, scope: WriteScope },
    RevokeGrant(GrantEntry),
    StoreApiKey { provider: String, key: String },
    RemoveCredential { provider: String, method: String },
    BeginSubscription { provider: String, method: String },
    SetModel { session: String, reference: String },
    LoadModels { provider: String },
    LoadSessions,
    LoadConfig,
    LoadTree { session: String },
    Rewind { session: String, ordinal: lh_core::EntryOrdinal },
    LoadPlan { session: String },
    WritePlan { session: String, entries: Vec<lh_core::PlanEntry> },
    SideRequest { session: String, question: String, cancel: std::sync::Arc<std::sync::atomic::AtomicBool> },
    LoadContext { session: String },
    RequestCompaction { session: String, instructions: Option<String> },
    BackgroundCommand { session: String },
    LoadTaskOutput { session: String, task_id: lh_core::TaskId },
    /// Start a turn for an idle session when a notification or input waits.
    EnsureTurn { session: String },
    LoadFiles { prefix: String },
    Notify { message: String },
    Copy { text: String },
    LoadAgents,
    LoadWorkflows,
    RunSubtask { session: String, backend: String, agent: String, task: String },
    RunWorkflow {
        session: String,
        name: String,
        path: std::path::PathBuf,
        origin: lh_core::WorkflowOrigin,
        arguments: String,
    },
    RunResearch {
        session: String,
        launch: Box<lh_core::ResearchLaunch>,
    },
    OpenChildSession { id: String },
    ReloadExtensions,
    Quit,
}