mod boot;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use microsandbox::Sandbox;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    sandbox::{
        access_grants::AccessGrants,
        error::SandboxError,
        guest_boot,
        mount_plan::GuestIdentity,
        progress::{ProgressTracker, SandboxProgress, TEXT_PROGRESS_INTERVAL},
        settings::{AccessRange, GuestConfig, SandboxSettings, guest_config},
    },
    session_debug_log::{DebugEventKind, SessionDebugLog},
    tools::tasks::current_timestamp,
};

use self::boot::{SandboxInstanceLock, start_guest};
pub(in crate::sandbox) use self::boot::{
    active_sandboxes_dir, create_with_cancellation, is_pid_tagged_sandbox_name,
    remove_sandbox_lock_file,
};

struct GuestState {
    sandbox: Sandbox,
    base: GuestConfig,
    full: GuestConfig,
    _lock: SandboxInstanceLock,
}


pub struct SessionSandbox {
    workspace_root: PathBuf,
    session_id: String,
    cache_dir: PathBuf,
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
    pub fn new(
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

    pub fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    pub async fn begin_turn(&self) {
        *self.turn_settings.lock().await =
            Some(SandboxSettings::resolve(&self.configuration.get()));
    }

    pub async fn end_turn(&self) {
        *self.turn_settings.lock().await = None;
    }

    pub fn end_turn_best_effort(&self) {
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

    pub fn host_user(&self) -> &str {
        &self.identity.user
    }

    pub async fn guest(
        &self,
        cancel: &CancellationToken,
        on_progress: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Sandbox, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        let mut state = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            guard = self.state.lock() => guard,
        };
        let mut once_hosts = self.once_hosts.lock().await;
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_egress = self.grants.egress_hosts().await;
        let base = guest_config(
            &settings,
            &self.workspace_root,
            &stored_paths,
            &stored_egress,
            &self.identity,
        );
        let mut full_egress = stored_egress.clone();
        full_egress.extend(once_hosts.iter().cloned());
        let full = guest_config(
            &settings,
            &self.workspace_root,
            &stored_paths,
            &full_egress,
            &self.identity,
        );

        let recreate = match state.as_ref() {
            None => true,
            Some(current) => current.base != base || current.full != full,
        };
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
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::SandboxLifecycle {
                    phase: "recreating".to_owned(),
                    cpus: Some(config.cpus),
                    memory_mb: Some(config.memory_mb),
                    disk_mb: Some(config.disk_mb),
                    open_network: Some(config.open_network),
                    detail: Some(config.image.clone()),
                },
            );
            let _ = old.sandbox.destroy().await;
        }
        if !recreating {
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::SandboxLifecycle {
                    phase: "starting".to_owned(),
                    cpus: Some(config.cpus),
                    memory_mb: Some(config.memory_mb),
                    disk_mb: Some(config.disk_mb),
                    open_network: Some(config.open_network),
                    detail: Some(config.image.clone()),
                },
            );
        }
        let (sandbox, instance_lock) = match start_guest(
            &self.cache_dir,
            &self.session_id,
            &config,
            &settings,
            cancel,
            on_progress,
        )
        .await
        {
            Ok(started) => started,
            Err(SandboxError::Interrupted) => {
                self.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::SandboxLifecycle {
                        phase: "interrupted".to_owned(),
                        cpus: Some(config.cpus),
                        memory_mb: Some(config.memory_mb),
                        disk_mb: Some(config.disk_mb),
                        open_network: Some(config.open_network),
                        detail: Some(config.image.clone()),
                    },
                );
                return Err(SandboxError::Interrupted);
            }
            Err(error) => {
                let detail = error.to_string();
                self.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::SandboxLifecycle {
                        phase: "boot_failed".to_owned(),
                        cpus: Some(config.cpus),
                        memory_mb: Some(config.memory_mb),
                        disk_mb: Some(config.disk_mb),
                        open_network: Some(config.open_network),
                        detail: Some(detail.clone()),
                    },
                );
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
        self.debug_log.record(
            current_timestamp(),
            DebugEventKind::SandboxLifecycle {
                phase: "started".to_owned(),
                cpus: Some(config.cpus),
                memory_mb: Some(config.memory_mb),
                disk_mb: Some(config.disk_mb),
                open_network: Some(config.open_network),
                detail: Some(config.image.clone()),
            },
        );
        Ok(sandbox)
    }

    pub async fn grant_once_hosts(&self, hosts: &[String]) {
        let mut once = self.once_hosts.lock().await;
        for host in hosts {
            if !once.contains(host) {
                once.push(host.clone());
            }
        }
    }

    pub async fn invalidate(&self) {
        let mut state = self.state.lock().await;
        if let Some(current) = state.take() {
            let _ = current.sandbox.destroy().await;
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::SandboxLifecycle {
                    phase: "invalidated".to_owned(),
                    cpus: None,
                    memory_mb: None,
                    disk_mb: None,
                    open_network: None,
                    detail: None,
                },
            );
        }
    }

    pub async fn stop(&self) {
        let mut state = self.state.lock().await;
        if let Some(current) = state.take() {
            let _ = current.sandbox.destroy().await;
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::SandboxLifecycle {
                    phase: "stopped".to_owned(),
                    cpus: None,
                    memory_mb: None,
                    disk_mb: None,
                    open_network: None,
                    detail: None,
                },
            );
        }
        self.once_hosts.lock().await.clear();
    }

    pub fn cached_range(&self) -> Option<AccessRange> {
        self.last_range
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub async fn access_range(&self) -> AccessRange {
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_egress = self.grants.egress_hosts().await;
        let once_hosts = self.once_hosts.lock().await.clone();
        let mut egress = stored_egress;
        egress.extend(once_hosts.iter().cloned());
        let config = guest_config(
            &settings,
            &self.workspace_root,
            &stored_paths,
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
                let _ = current.sandbox.destroy().await;
                drop(current._lock);
            });
        }
    }
}

