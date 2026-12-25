use lh_core::api::config::WriteScope;

use crate::{
    config::GrantEntry,
    login::CustomProviderSpec,
    models::{ModelPickerTarget, ModelSlot},
};

#[derive(Clone, Debug)]
pub enum Effect {
    Submit {
        session: String,
        text: String,
    },
    Interrupt {
        session: String,
    },
    OpenSession {
        id: String,
    },
    NewSession,
    WriteConfig {
        key: String,
        value: String,
        scope: WriteScope,
    },
    WriteConfigMany {
        entries: Vec<(String, String)>,
        scope: WriteScope,
    },
    WriteSetting {
        key: String,
        value: String,
        scope: WriteScope,
    },
    WriteSettingMany {
        entries: Vec<(String, String)>,
        scope: WriteScope,
    },
    ResetConfig {
        key: String,
        scope: WriteScope,
    },
    ResetConfigMany {
        keys: Vec<String>,
        scope: WriteScope,
    },
    ResetSettingMany {
        keys: Vec<String>,
        scope: WriteScope,
    },
    SetModelProtocol {
        model_ref: String,
        protocol: lh_core::api::models::WireProtocol,
        scope: WriteScope,
    },
    ClearModelProtocol {
        model_ref: String,
        scope: WriteScope,
    },
    RevokeGrant(GrantEntry),
    StoreApiKey {
        provider: String,
        key: String,
    },
    RemoveCredential {
        provider: String,
        method: String,
    },
    BeginSubscription {
        provider: String,
        method: String,
    },
    CreateCustomProvider(CustomProviderSpec),
    CreateStarterExtension {
        spec: lh_core::api::extensions::StarterExtensionSpec,
        scope: lh_core::api::extensions::InstallScope,
    },
    InstallExtension {
        source: String,
        scope: lh_core::api::extensions::InstallScope,
    },
    ApplyExtensionConfig(crate::config::ExtensionConfigApply),
    RefreshProviders,
    SetModel {
        session: String,
        reference: String,
        scope: WriteScope,
    },
    LoadModels {
        target: ModelPickerTarget,
        provider_filter: Option<String>,
        scope: WriteScope,
        focus_effort: bool,
    },
    LoadConfigModelSlot {
        slot: ModelSlot,
        scope: WriteScope,
    },
    LoadOnboardingModels {
        scope: WriteScope,
    },
    LoadSessions,
    LoadConfig(Option<super::state::ConfigOpenTarget>),
    LoadTree {
        session: String,
    },
    ForkSession {
        session: String,
    },
    Rewind {
        session: String,
        ordinal: Option<lh_core::api::session::EntryOrdinal>,
        prefill: Option<String>,
    },
    LoadPlan {
        session: String,
    },
    WritePlan {
        session: String,
        entries: Vec<lh_core::api::session::PlanEntry>,
    },
    SideRequest {
        session: String,
        question: String,
        cancel: tokio_util::sync::CancellationToken,
    },
    MeasureContext {
        session: String,
    },
    LoadContext {
        session: String,
    },
    RequestCompaction {
        session: String,
        instructions: Option<String>,
    },
    BackgroundCommand {
        session: String,
    },
    LoadTaskOutput {
        session: String,
        task_id: lh_core::api::session::TaskId,
    },
    EnsureTurn {
        session: String,
    },
    LoadFiles {
        request_id: u64,
        session: String,
        prefix: String,
    },
    RefreshSkills,
    LoadSkill {
        session: String,
        name: String,
        args: String,
        typed: Option<String>,
    },
    Copy {
        text: String,
    },
    ExportTranscript {
        session: String,
        path: Option<String>,
    },
    LoadAgents {
        direct_args: Option<String>,
    },
    LoadDynamicWorkflows {
        direct_args: Option<String>,
    },
    RunSubtask {
        session: String,
        agent: String,
        task: String,
    },
    RunDynamicWorkflow {
        session: String,
        name: String,
        path: std::path::PathBuf,
        origin: lh_core::api::dynamic_workflows::DynamicWorkflowOrigin,
        arguments: String,
    },
    RunDeepResearch {
        session: String,
        launch: Box<lh_core::api::deep_research::DeepResearchLaunch>,
    },
    OpenChildSession {
        id: String,
    },
    ResumeChild {
        session: String,
        child_id: lh_core::api::storage::SessionId,
    },
    StopBackgroundCommand {
        session: String,
        task_id: lh_core::api::session::TaskId,
    },
    CancelChild {
        session: String,
        child_id: lh_core::api::storage::SessionId,
    },
    ReloadExtensions,
    Quit,
}
