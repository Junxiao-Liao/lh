mod boot;
mod directory_masks;

use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use microsandbox::Sandbox;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    sandbox::{
        access_grants::AccessGrants,
        error::SandboxError,
        mount_plan::GuestIdentity,
        private_directories::{is_private, lh_directories},
        settings::{AccessRange, GuestConfig, GuestDirectories, SandboxSettings, guest_config},
    },
    session_debug_log::{DebugEventKind, SessionDebugLog},
    tools::tasks::current_timestamp,
};

use self::boot::start_guest;
pub(in crate::sandbox) use self::boot::{
    SandboxInstanceLock, create_with_cancellation, is_pid_tagged_sandbox_name,
    remove_sandbox_lock_file,
};

struct GuestState {
    sandbox: Sandbox,
    base: GuestConfig,
    full: GuestConfig,
    _lock: SandboxInstanceLock,
}

pub(crate) struct SessionSandbox {
    workspace_root: PathBuf,
    session_id: String,
    cache_dir: PathBuf,
    private_directories: Vec<PathBuf>,
    identity: GuestIdentity,
    configuration: SharedConfiguration,
    grants: Arc<dyn AccessGrants>,
    state: Mutex<Option<GuestState>>,
    once_hosts: Mutex<Vec<String>>,
    last_range: RwLock<Option<AccessRange>>,
    turn_settings: Mutex<Option<SandboxSettings>>,
    debug_log: Arc<SessionDebugLog>,
}

impl SessionSandbox {
    pub(crate) fn new(
        workspace_root: PathBuf,
        session_id: String,
        cache_dir: PathBuf,
        configuration: SharedConfiguration,
        grants: Arc<dyn AccessGrants>,
    ) -> Self {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
        let (uid, gid) = super::host_ids::current_uid_gid();
        let identity = GuestIdentity {
            home: format!("/home/{user}"),
            user,
            uid,
            gid,
        };
        Self {
            workspace_root,
            session_id,
            cache_dir,
            private_directories: lh_directories(),
            identity,
            configuration,
            grants,
            state: Mutex::new(None),
            once_hosts: Mutex::new(Vec::new()),
            last_range: RwLock::new(None),
            turn_settings: Mutex::new(None),
            debug_log: SessionDebugLog::noop(),
        }
    }

    pub(crate) fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    pub(crate) async fn begin_turn(&self) {
        *self.turn_settings.lock().await =
            Some(SandboxSettings::resolve(&self.configuration.get()));
    }

    pub(crate) async fn end_turn(&self) {
        *self.turn_settings.lock().await = None;
    }

    pub(crate) fn end_turn_best_effort(&self) {
        if let Ok(mut guard) = self.turn_settings.try_lock() {
            *guard = None;
        }
    }

    async fn settings(&self) -> SandboxSettings {
        match self.turn_settings.lock().await.clone() {
            Some(settings) => settings,
            None => SandboxSettings::resolve(&self.configuration.get()),
        }
    }

    pub(crate) fn host_user(&self) -> &str {
        &self.identity.user
    }

    pub(crate) async fn guest(
        &self,
        cancel: &CancellationToken,
        on_progress: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Sandbox, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        if is_private(&self.workspace_root, &self.private_directories) {
            return Err(SandboxError::WorkspaceInsideState {
                workspace: self.workspace_root.clone(),
            });
        }
        let mut state = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            guard = self.state.lock() => guard,
        };
        let mut once_hosts = self.once_hosts.lock().await;
        let (settings, base, full) = self.build_configs(&once_hosts).await;

        let recreate = state
            .as_ref()
            .is_none_or(|current| current.base != base || current.full != full);
        if !recreate && let Some(current) = state.as_ref() {
            return Ok(current.sandbox.clone());
        }
        let base_changed = state.as_ref().is_some_and(|current| current.base != base);
        let config = if base_changed {
            once_hosts.clear();
            base.clone()
        } else {
            full.clone()
        };
        let recreating = state.is_some();
        if let Some(old) = state.take() {
            self.record_lifecycle("recreating", Some(&config), Some(config.image.clone()));
            let _ = Box::pin(old.sandbox.destroy()).await;
        }
        if !recreating {
            self.record_lifecycle("starting", Some(&config), Some(config.image.clone()));
        }
        let (sandbox, instance_lock) = match Box::pin(start_guest(
            &self.cache_dir,
            &self.session_id,
            &config,
            &settings,
            cancel,
            on_progress,
        ))
        .await
        {
            Ok(started) => started,
            Err(SandboxError::Interrupted) => {
                self.record_lifecycle("interrupted", Some(&config), Some(config.image.clone()));
                return Err(SandboxError::Interrupted);
            }
            Err(error) => {
                let detail = error.to_string();
                self.record_lifecycle("boot_failed", Some(&config), Some(detail.clone()));
                self.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::Error {
                        operation: "sandbox_boot".to_owned(),
                        context: Some(config.image.clone()),
                        message: detail,
                    },
                );
                return Err(error);
            }
        };
        let applied_full = if base_changed {
            base.clone()
        } else {
            full.clone()
        };
        *state = Some(GuestState {
            sandbox: sandbox.clone(),
            base,
            full: applied_full,
            _lock: instance_lock,
        });
        self.set_range(&config);
        self.record_lifecycle("started", Some(&config), Some(config.image.clone()));
        Ok(sandbox)
    }

    fn directories<'a>(&'a self, granted_paths: &'a [PathBuf]) -> GuestDirectories<'a> {
        GuestDirectories {
            workspace_root: &self.workspace_root,
            granted_paths,
            private_directories: &self.private_directories,
        }
    }

    async fn build_configs(
        &self,
        once_hosts: &[String],
    ) -> (SandboxSettings, GuestConfig, GuestConfig) {
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_egress = self.grants.egress_hosts().await;
        let base = guest_config(
            &settings,
            &self.directories(&stored_paths),
            &stored_egress,
            &self.identity,
        );
        let mut full_egress = stored_egress;
        full_egress.extend(once_hosts.iter().cloned());
        let full = guest_config(
            &settings,
            &self.directories(&stored_paths),
            &full_egress,
            &self.identity,
        );
        (settings, base, full)
    }

    fn record_lifecycle(&self, phase: &str, config: Option<&GuestConfig>, detail: Option<String>) {
        self.debug_log.record(
            current_timestamp(),
            DebugEventKind::SandboxLifecycle {
                phase: phase.to_owned(),
                cpus: config.map(|cfg| cfg.cpus),
                memory_mb: config.map(|cfg| cfg.memory_mb),
                disk_mb: config.map(|cfg| cfg.disk_mb),
                open_network: config.map(|cfg| cfg.open_network),
                detail,
            },
        );
    }

    pub(crate) async fn grant_once_hosts(&self, hosts: &[String]) {
        let mut once = self.once_hosts.lock().await;
        for host in hosts {
            if !once.contains(host) {
                once.push(host.clone());
            }
        }
    }

    pub(crate) async fn invalidate(&self) {
        let mut state = self.state.lock().await;
        if let Some(current) = state.take() {
            let _ = Box::pin(current.sandbox.destroy()).await;
            self.record_lifecycle("invalidated", None, None);
        }
    }

    pub(crate) async fn stop(&self) {
        let mut state = self.state.lock().await;
        if let Some(current) = state.take() {
            let _ = Box::pin(current.sandbox.destroy()).await;
            self.record_lifecycle("stopped", None, None);
        }
        self.once_hosts.lock().await.clear();
    }

    pub(crate) fn cached_range(&self) -> Option<AccessRange> {
        self.last_range
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub(crate) async fn access_range(&self) -> AccessRange {
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_egress = self.grants.egress_hosts().await;
        let once_hosts = self.once_hosts.lock().await.clone();
        let mut egress = stored_egress;
        egress.extend(once_hosts.iter().cloned());
        let config = guest_config(
            &settings,
            &self.directories(&stored_paths),
            &egress,
            &self.identity,
        );
        AccessRange::from_config(&config, &self.workspace_root)
    }

    fn set_range(&self, config: &GuestConfig) {
        let range = AccessRange::from_config(config, &self.workspace_root);
        *self
            .last_range
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(range);
    }
}

impl Drop for SessionSandbox {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.try_lock()
            && let Some(current) = state.take()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            handle.spawn(async move {
                let _ = Box::pin(current.sandbox.destroy()).await;
                drop(current._lock);
            });
        }
    }
}
