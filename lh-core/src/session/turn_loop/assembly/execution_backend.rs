use std::{path::Path, sync::Arc};

use crate::{
    configuration::SharedConfiguration,
    extensions::LoadedExtension,
    provider::{CatalogStore, ProviderFactory},
    session::{ChildAssembly, ChildDatabaseOpeners, ChildRegistry},
    session_debug_log::SessionDebugLog,
    session_events::EventSink,
    store::SessionDatabase,
    tools::{Answerer, BashExecutor, FileAccess, ProjectGrantStore, Reviewer},
};

use crate::session::turn_loop::engine::ChildContext;

#[cfg(feature = "sandbox")]
#[derive(Clone)]
pub(in crate::session::turn_loop) struct SandboxHandle(Arc<crate::sandbox::SessionSandbox>);

#[cfg(not(feature = "sandbox"))]
#[derive(Clone)]
pub(in crate::session::turn_loop) struct SandboxHandle;

#[cfg(feature = "sandbox")]
impl SandboxHandle {
    pub(in crate::session::turn_loop) async fn begin_turn(&self) {
        self.0.begin_turn().await;
    }

    pub(in crate::session::turn_loop) async fn end_turn(&self) {
        self.0.end_turn().await;
    }

    pub(in crate::session::turn_loop) fn end_turn_best_effort(&self) {
        self.0.end_turn_best_effort();
    }

    pub(in crate::session::turn_loop) async fn stop(&self) {
        Box::pin(self.0.stop()).await;
    }

    pub(in crate::session::turn_loop) async fn access_range(&self) -> crate::sandbox::AccessRange {
        self.0.access_range().await
    }

    pub(in crate::session::turn_loop) fn cached_range(
        &self,
    ) -> Option<crate::sandbox::AccessRange> {
        self.0.cached_range()
    }
}

#[cfg(not(feature = "sandbox"))]
impl SandboxHandle {
    pub(in crate::session::turn_loop) async fn begin_turn(&self) {}

    pub(in crate::session::turn_loop) async fn end_turn(&self) {}

    pub(in crate::session::turn_loop) fn end_turn_best_effort(&self) {}

    pub(in crate::session::turn_loop) async fn stop(&self) {}
}

pub(in crate::session::turn_loop) struct ExecutionBackend {
    pub bash_executor: Arc<dyn BashExecutor>,
    pub file_access: Arc<dyn FileAccess>,
    pub sandbox: SandboxHandle,
}

pub(in crate::session::turn_loop) struct ExecutionBackendRequest<'a> {
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
    pub database: &'a SessionDatabase,
    pub project_grants: &'a ProjectGrantStore,
    pub configuration: &'a SharedConfiguration,
    pub debug_log: &'a Arc<SessionDebugLog>,
    pub child: Option<&'a ChildContext>,
}

pub(in crate::session::turn_loop) struct ChildAssemblyRequest<'a> {
    pub workspace_root: &'a Path,
    pub database: &'a SessionDatabase,
    pub configuration: &'a SharedConfiguration,
    pub factory: &'a ProviderFactory,
    pub catalog: &'a CatalogStore,
    pub reviewer: &'a Arc<dyn Reviewer>,
    pub answerer: &'a Arc<dyn Answerer>,
    pub project_grants: &'a ProjectGrantStore,
    pub extensions: &'a [LoadedExtension],
    pub events: &'a Arc<dyn EventSink>,
    pub thinking: f64,
    pub openers: ChildDatabaseOpeners,
    pub sandbox: &'a SandboxHandle,
}

#[cfg(feature = "sandbox")]
pub(in crate::session::turn_loop) fn build_execution_backend(
    request: &ExecutionBackendRequest<'_>,
) -> ExecutionBackend {
    use crate::{
        project_state::current_user_state_roots,
        sandbox::{GuestBashExecutor, SessionSandbox},
        tools::{HostFileAccess, SessionGrants},
    };

    let ExecutionBackendRequest {
        workspace_root,
        session_id,
        database,
        project_grants,
        configuration,
        debug_log,
        child,
    } = *request;
    let supervisor = match child {
        Some(child) => Arc::clone(&child.sandbox),
        None => {
            let grants = Arc::new(
                crate::session::turn_loop::sandbox_grants::SandboxGrantReader::new(
                    SessionGrants::new(database),
                    project_grants.clone(),
                ),
            );
            let cache_dir = current_user_state_roots().sandbox_cache_dir();
            Arc::new(
                SessionSandbox::new(
                    workspace_root.to_path_buf(),
                    session_id.to_owned(),
                    cache_dir,
                    configuration.clone(),
                    grants,
                )
                .with_debug_log(Arc::clone(debug_log)),
            )
        }
    };
    ExecutionBackend {
        bash_executor: Arc::new(GuestBashExecutor::new(Arc::clone(&supervisor))),
        file_access: Arc::new(HostFileAccess),
        sandbox: SandboxHandle(supervisor),
    }
}

#[cfg(not(feature = "sandbox"))]
pub(in crate::session::turn_loop) fn build_execution_backend(
    request: &ExecutionBackendRequest<'_>,
) -> ExecutionBackend {
    use crate::tools::{HostBashExecutor, HostFileAccess};

    let _ = (
        request.workspace_root,
        request.session_id,
        request.database,
        request.project_grants,
        request.configuration,
        request.debug_log,
        request.child,
    );
    ExecutionBackend {
        bash_executor: Arc::new(HostBashExecutor),
        file_access: Arc::new(HostFileAccess),
        sandbox: SandboxHandle,
    }
}

#[cfg(feature = "sandbox")]
pub(in crate::session::turn_loop) fn build_child_assembly(
    request: ChildAssemblyRequest<'_>,
) -> ChildAssembly {
    ChildAssembly {
        workspace_root: request.workspace_root.to_path_buf(),
        parent_id: request.database.id().clone(),
        parent_database: request.database.clone(),
        configuration: request.configuration.clone(),
        provider_factory: request.factory.clone(),
        catalog: request.catalog.clone(),
        reviewer: Arc::clone(request.reviewer),
        answerer: Arc::clone(request.answerer),
        project_grants: request.project_grants.clone(),
        extensions: request.extensions.to_vec(),
        events: Arc::clone(request.events),
        thinking: request.thinking,
        openers: request.openers,
        sandbox: Arc::clone(&request.sandbox.0),
    }
}

#[cfg(not(feature = "sandbox"))]
pub(in crate::session::turn_loop) fn build_child_assembly(
    request: ChildAssemblyRequest<'_>,
) -> ChildAssembly {
    let _ = request.sandbox;
    ChildAssembly {
        workspace_root: request.workspace_root.to_path_buf(),
        parent_id: request.database.id().clone(),
        parent_database: request.database.clone(),
        configuration: request.configuration.clone(),
        provider_factory: request.factory.clone(),
        catalog: request.catalog.clone(),
        reviewer: Arc::clone(request.reviewer),
        answerer: Arc::clone(request.answerer),
        project_grants: request.project_grants.clone(),
        extensions: request.extensions.to_vec(),
        events: Arc::clone(request.events),
        thinking: request.thinking,
        openers: request.openers,
    }
}

pub(in crate::session::turn_loop) struct ChildBuildContext<'a> {
    pub workspace_root: &'a Path,
    pub database: &'a SessionDatabase,
    pub configuration: &'a SharedConfiguration,
    pub catalog: &'a CatalogStore,
    pub reviewer: &'a Arc<dyn Reviewer>,
    pub answerer: &'a Arc<dyn Answerer>,
    pub project_grants: &'a ProjectGrantStore,
    pub extensions: &'a [LoadedExtension],
    pub events: &'a Arc<dyn EventSink>,
    pub thinking: f64,
    pub sandbox: &'a SandboxHandle,
    pub debug_log: &'a Arc<SessionDebugLog>,
}

pub(in crate::session::turn_loop) fn build_children(
    child: Option<&ChildContext>,
    provider_factory: Option<&ProviderFactory>,
    child_openers: Option<ChildDatabaseOpeners>,
    ctx: &ChildBuildContext<'_>,
) -> Option<Arc<ChildRegistry>> {
    let (None, Some(factory), Some(openers)) = (child, provider_factory, child_openers) else {
        return None;
    };
    let assembly = build_child_assembly(ChildAssemblyRequest {
        workspace_root: ctx.workspace_root,
        database: ctx.database,
        configuration: ctx.configuration,
        factory,
        catalog: ctx.catalog,
        reviewer: ctx.reviewer,
        answerer: ctx.answerer,
        project_grants: ctx.project_grants,
        extensions: ctx.extensions,
        events: ctx.events,
        thinking: ctx.thinking,
        openers,
        sandbox: ctx.sandbox,
    });
    Some(Arc::new(ChildRegistry::with_debug_log(
        ctx.database,
        assembly,
        Arc::clone(ctx.debug_log),
    )))
}
