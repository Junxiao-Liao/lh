use std::{path::Path, sync::Arc};

use crate::{
    configuration::SharedConfiguration,
    extensions::LoadedExtension,
    provider::{CatalogStore, ProviderFactory},
    session::{ChildAssembly, ChildDatabaseOpener},
    session_debug_log::SessionDebugLog,
    session_events::EventSink,
    store::SessionDatabase,
    tools::{Answerer, ApprovalGate, BashExecutor, FileAccess, ProjectGrantStore, Reviewer},
};

use super::engine::ChildContext;

#[cfg(feature = "sandbox")]
#[derive(Clone)]
pub(super) struct SandboxHandle(Arc<crate::sandbox::SessionSandbox>);

#[cfg(not(feature = "sandbox"))]
#[derive(Clone)]
pub(super) struct SandboxHandle;

#[cfg(feature = "sandbox")]
impl SandboxHandle {
    pub(super) async fn begin_turn(&self) {
        self.0.begin_turn().await;
    }

    pub(super) async fn end_turn(&self) {
        self.0.end_turn().await;
    }

    pub(super) async fn stop(&self) {
        self.0.stop().await;
    }

    pub(super) async fn access_range(&self) -> crate::sandbox::AccessRange {
        self.0.access_range().await
    }

    pub(super) fn cached_range(&self) -> Option<crate::sandbox::AccessRange> {
        self.0.cached_range()
    }
}

#[cfg(not(feature = "sandbox"))]
impl SandboxHandle {
    pub(super) async fn begin_turn(&self) {}

    pub(super) async fn end_turn(&self) {}

    pub(super) async fn stop(&self) {}
}

pub(super) struct ExecutionBackend {
    pub bash_executor: Arc<dyn BashExecutor>,
    pub file_access: Arc<dyn FileAccess>,
    pub sandbox: SandboxHandle,
}

#[cfg(feature = "sandbox")]
pub(super) fn build_execution_backend(
    workspace_root: &Path,
    session_id: &str,
    database: &SessionDatabase,
    project_grants: &ProjectGrantStore,
    configuration: &SharedConfiguration,
    debug_log: &Arc<SessionDebugLog>,
    child: Option<&ChildContext>,
) -> ExecutionBackend {
    use std::path::PathBuf;

    use crate::{
        project_state::sandbox_cache_directory,
        sandbox::{GuestBashExecutor, GuestFileAccess, SessionSandbox},
        tools::SessionGrants,
    };

    let supervisor = match child {
        Some(child) => Arc::clone(&child.sandbox),
        None => {
            let grants = Arc::new(super::sandbox_grants::SandboxGrantReader::new(
                SessionGrants::new(database),
                project_grants.clone(),
                workspace_root.to_path_buf(),
            ));
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| workspace_root.to_path_buf());
            Arc::new(
                SessionSandbox::new(
                    workspace_root.to_path_buf(),
                    session_id.to_owned(),
                    sandbox_cache_directory(&home),
                    configuration.clone(),
                    grants,
                )
                .with_debug_log(Arc::clone(debug_log)),
            )
        }
    };
    ExecutionBackend {
        bash_executor: Arc::new(GuestBashExecutor::new(Arc::clone(&supervisor))),
        file_access: Arc::new(GuestFileAccess::new(Arc::clone(&supervisor))),
        sandbox: SandboxHandle(supervisor),
    }
}

#[cfg(not(feature = "sandbox"))]
pub(super) fn build_execution_backend(
    _workspace_root: &Path,
    _session_id: &str,
    _database: &SessionDatabase,
    _project_grants: &ProjectGrantStore,
    _configuration: &SharedConfiguration,
    _debug_log: &Arc<SessionDebugLog>,
    _child: Option<&ChildContext>,
) -> ExecutionBackend {
    use crate::tools::{HostBashExecutor, HostFileAccess};

    ExecutionBackend {
        bash_executor: Arc::new(HostBashExecutor),
        file_access: Arc::new(HostFileAccess),
        sandbox: SandboxHandle,
    }
}

#[cfg(feature = "sandbox")]
#[allow(clippy::too_many_arguments)]
pub(super) fn build_child_assembly(
    workspace_root: &Path,
    database: &SessionDatabase,
    configuration: &SharedConfiguration,
    factory: &ProviderFactory,
    catalog: &CatalogStore,
    reviewer: &Arc<dyn Reviewer>,
    answerer: &Arc<dyn Answerer>,
    project_grants: &ProjectGrantStore,
    extensions: &[LoadedExtension],
    events: &Arc<dyn EventSink>,
    thinking: f64,
    opener: ChildDatabaseOpener,
    approval: &Arc<ApprovalGate>,
    sandbox: &SandboxHandle,
) -> ChildAssembly {
    ChildAssembly {
        workspace_root: workspace_root.to_path_buf(),
        parent_id: database.id().clone(),
        parent_database: database.clone(),
        configuration: configuration.clone(),
        provider_factory: factory.clone(),
        catalog: catalog.clone(),
        reviewer: Arc::clone(reviewer),
        answerer: Arc::clone(answerer),
        project_grants: project_grants.clone(),
        extensions: extensions.to_vec(),
        events: Arc::clone(events),
        thinking,
        opener,
        parent_gate: Arc::clone(approval),
        sandbox: Arc::clone(&sandbox.0),
    }
}

#[cfg(not(feature = "sandbox"))]
#[allow(clippy::too_many_arguments)]
pub(super) fn build_child_assembly(
    workspace_root: &Path,
    database: &SessionDatabase,
    configuration: &SharedConfiguration,
    factory: &ProviderFactory,
    catalog: &CatalogStore,
    reviewer: &Arc<dyn Reviewer>,
    answerer: &Arc<dyn Answerer>,
    project_grants: &ProjectGrantStore,
    extensions: &[LoadedExtension],
    events: &Arc<dyn EventSink>,
    thinking: f64,
    opener: ChildDatabaseOpener,
    approval: &Arc<ApprovalGate>,
    _sandbox: &SandboxHandle,
) -> ChildAssembly {
    ChildAssembly {
        workspace_root: workspace_root.to_path_buf(),
        parent_id: database.id().clone(),
        parent_database: database.clone(),
        configuration: configuration.clone(),
        provider_factory: factory.clone(),
        catalog: catalog.clone(),
        reviewer: Arc::clone(reviewer),
        answerer: Arc::clone(answerer),
        project_grants: project_grants.clone(),
        extensions: extensions.to_vec(),
        events: Arc::clone(events),
        thinking,
        opener,
        parent_gate: Arc::clone(approval),
    }
}
