use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_client_protocol::{Error, Result};
use lh_core::{
    api::extensions::FailClosedTrust,
    bootstrap::{WorkspaceRuntime, WorkspaceRuntimeConfig},
};
use tokio::sync::{mpsc, oneshot, watch};

use crate::{
    acp::domain::{DomainUpdate, NoticeSeverityIr},
    engine::now_ms,
    ext::ensure_auto_installed,
    paths,
    startup::{frontend_config_keys, ignored_settings::ignored_settings_notice},
    storage_cleanup::spawn_storage_cleanup,
};

type ReloadReply = oneshot::Sender<Result<Arc<WorkspaceRuntime>>>;

struct PublishedRuntime {
    runtime: Arc<WorkspaceRuntime>,
    reloading: bool,
}

pub(crate) struct WorkspaceContext {
    pub root: PathBuf,
    pub home: PathBuf,
    published: watch::Receiver<PublishedRuntime>,
    reloads: mpsc::UnboundedSender<ReloadReply>,
    session_opened: AtomicBool,
}

impl WorkspaceContext {
    pub(super) async fn open(root: PathBuf) -> Result<Self> {
        let home = paths::home();
        let home_for_sync = home.clone();
        let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;
        let runtime = WorkspaceRuntime::open(WorkspaceRuntimeConfig {
            workspace_root: root.clone(),
            home: home.clone(),
            explicit_extensions: &[],
            frontend_keys: frontend_config_keys(),
            trust: &FailClosedTrust,
            interrupt: Arc::new(AtomicBool::new(false)),
            now: now_ms(),
        })
        .await
        .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let (publisher, published) = watch::channel(PublishedRuntime {
            runtime: Arc::new(runtime),
            reloading: false,
        });
        let (reloads, requested) = mpsc::unbounded_channel();
        tokio::spawn(reload_on_request(publisher, requested));
        Ok(Self {
            root,
            home,
            published,
            reloads,
            session_opened: AtomicBool::new(false),
        })
    }

    pub(super) async fn runtime(&self) -> Arc<WorkspaceRuntime> {
        let mut published = self.published.clone();
        let _ = published.wait_for(|published| !published.reloading).await;
        Arc::clone(&published.borrow().runtime)
    }

    pub(super) async fn reload(&self) -> Result<Arc<WorkspaceRuntime>> {
        let (reply, reloaded) = oneshot::channel();
        drop(self.reloads.send(reply));
        reloaded
            .await
            .unwrap_or_else(|closed| Err(Error::internal_error().data(closed.to_string())))
    }

    pub(super) fn after_first_session(
        &self,
        runtime: &WorkspaceRuntime,
        updates: &mpsc::UnboundedSender<DomainUpdate>,
    ) {
        if self.session_opened.swap(true, Ordering::Relaxed) {
            return;
        }
        let configuration = runtime.configuration().configuration();
        spawn_storage_cleanup(&self.root, &self.home, configuration);
        if let Some(message) = ignored_settings_notice(configuration) {
            let _ = updates.send(DomainUpdate::Notice {
                severity: NoticeSeverityIr::Warning,
                message,
            });
        }
    }
}

async fn reload_on_request(
    publisher: watch::Sender<PublishedRuntime>,
    mut requested: mpsc::UnboundedReceiver<ReloadReply>,
) {
    while let Some(reply) = requested.recv().await {
        publisher.send_modify(|published| published.reloading = true);
        let current = Arc::clone(&publisher.borrow().runtime);
        let reloaded = Box::pin(reload(&current)).await;
        publisher.send_modify(|published| {
            published.reloading = false;
            if let Ok(runtime) = &reloaded {
                published.runtime = Arc::clone(runtime);
            }
        });
        drop(reply.send(reloaded));
    }
}

async fn reload(current: &WorkspaceRuntime) -> Result<Arc<WorkspaceRuntime>> {
    current
        .with_reloaded_extensions(
            &[],
            frontend_config_keys(),
            &FailClosedTrust,
            Arc::new(AtomicBool::new(false)),
            now_ms(),
        )
        .await
        .map(Arc::new)
        .map_err(|error| Error::internal_error().data(error.to_string()))
}
