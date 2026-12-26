mod boot;
mod directory_masks;
mod guests;

use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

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

pub(in crate::sandbox) use self::boot::{
    create_with_cancellation, is_pid_tagged_sandbox_name, lock_sandbox, remove_sandbox_lock_file,
};
pub(in crate::sandbox) use self::guests::Guest;
use self::{
    boot::{sandbox_name, start_guest},
    guests::{Guests, RunningGuest},
};

pub(crate) struct SessionSandbox {
    workspace_root: PathBuf,
    session_id: String,
    cache_dir: PathBuf,
    private_directories: Vec<PathBuf>,
    identity: GuestIdentity,
    configuration: SharedConfiguration,
    grants: Arc<dyn AccessGrants>,
    guests: Mutex<Guests>,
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
            guests: Mutex::new(Guests::default()),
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

    pub(in crate::sandbox) async fn guest(
        &self,
        cancel: &CancellationToken,
        on_progress: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Guest, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        if is_private(&self.workspace_root, &self.private_directories) {
            return Err(SandboxError::WorkspaceInsideState {
                workspace: self.workspace_root.clone(),
            });
        }
        let mut guests = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            guard = self.guests.lock() => guard,
        };
        let mut once_hosts = self.once_hosts.lock().await;
        let (settings, base, full) = self.build_configs(&once_hosts).await;

        if let Some(current) = guests.current.as_ref()
            && current.base == base
            && current.full == full
        {
            let looked = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
                looked = current.look_at_files_anew() => looked,
            };
            if let Err(message) = looked {
                self.record_error("sandbox_files", &current.full.image, message);
            }
            return Ok(current.for_a_command(None));
        }
        let base_changed = guests
            .current
            .as_ref()
            .is_some_and(|current| current.base != base);
        let config = if base_changed {
            once_hosts.clear();
            base.clone()
        } else {
            full.clone()
        };
        let phase = match guests.current {
            Some(_) => "recreating",
            None => "starting",
        };
        self.record_lifecycle(phase, Some(&config), Some(config.image.clone()));
        Box::pin(self.destroy(guests.replace_current(&base), "stopped")).await;
        let (sandbox, instance_lock) = match Box::pin(start_guest(
            &self.cache_dir,
            &sandbox_name(&self.session_id, guests.number_of_the_next()),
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
                self.record_error("sandbox_boot", &config.image, detail);
                return Err(error);
            }
        };
        self.set_range(&config);
        self.record_lifecycle("started", Some(&config), Some(config.image.clone()));
        Ok(guests.start_with(RunningGuest {
            sandbox,
            base,
            full: config,
            commands: Arc::default(),
            _lock: instance_lock,
        }))
    }

    fn record_error(&self, operation: &str, image: &str, message: String) {
        self.debug_log.record(
            current_timestamp(),
            DebugEventKind::Error {
                operation: operation.to_owned(),
                context: Some(image.to_owned()),
                message,
            },
        );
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

    pub(in crate::sandbox) async fn end_command(&self, guest: Guest) {
        drop(guest);
        let mut guests = self.guests.lock().await;
        Box::pin(self.destroy(guests.remove_unused(), "stopped")).await;
    }

    pub(in crate::sandbox) async fn invalidate(&self, guest: &Guest) {
        let mut guests = self.guests.lock().await;
        Box::pin(self.destroy(guests.remove(guest), "invalidated")).await;
    }

    pub(crate) async fn stop(&self) {
        let mut guests = self.guests.lock().await;
        Box::pin(self.destroy(guests.remove_all(), "stopped")).await;
        self.once_hosts.lock().await.clear();
    }

    async fn destroy(&self, guests: Vec<RunningGuest>, phase: &str) {
        for guest in guests {
            Box::pin(guest.destroy()).await;
            self.record_lifecycle(phase, None, None);
        }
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
        let guests = self.guests.get_mut().remove_all();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                for guest in guests {
                    Box::pin(guest.destroy()).await;
                }
            });
        }
    }
}
