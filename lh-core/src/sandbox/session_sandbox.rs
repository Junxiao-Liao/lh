use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use fs4::fs_std::FileExt;
use microsandbox::{NetworkPolicy, Sandbox};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    tools::tasks::current_timestamp,
};

use super::{
    access_grants::AccessGrants,
    error::SandboxError,
    guest_boot,
    mount_plan::GuestIdentity,
    progress::{ProgressTracker, SandboxProgress, TEXT_PROGRESS_INTERVAL},
    settings::{AccessRange, GuestConfig, SandboxSettings, guest_config},
};

struct GuestState {
    sandbox: Sandbox,
    base: GuestConfig,
    full: GuestConfig,
    _lock: SandboxInstanceLock,
}

pub(super) struct SandboxInstanceLock {
    path: PathBuf,
    file: Option<File>,
}

impl SandboxInstanceLock {
    pub(super) fn try_acquire(cache_dir: &Path, name: &str) -> Option<Self> {
        let dir = active_sandboxes_dir(cache_dir);
        fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{name}.lock"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .ok()?;
        match file.try_lock_exclusive() {
            Ok(true) => Some(Self {
                path,
                file: Some(file),
            }),
            _ => None,
        }
    }
}

impl Drop for SandboxInstanceLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
    }
}

pub(super) fn active_sandboxes_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("active-sandboxes")
}

pub(super) fn remove_sandbox_lock_file(cache_dir: &Path, name: &str) {
    let _ = fs::remove_file(active_sandboxes_dir(cache_dir).join(format!("{name}.lock")));
}

pub(super) fn is_pid_tagged_sandbox_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("lh-") else {
        return false;
    };
    let Some((pid, tail)) = rest.split_once('-') else {
        return false;
    };
    !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()) && !tail.is_empty()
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

async fn start_guest(
    cache_dir: &std::path::Path,
    session_id: &str,
    config: &GuestConfig,
    settings: &SandboxSettings,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&str) + Send + Sync),
) -> Result<(Sandbox, SandboxInstanceLock), SandboxError> {
    super::runtime::ensure_backend(cache_dir, cancel, &|progress| {
        on_progress(&progress.message);
    })
    .await?;
    let name = sandbox_name(session_id);
    let instance_lock = SandboxInstanceLock::try_acquire(cache_dir, &name).ok_or_else(|| {
        SandboxError::BootFailed {
            detail: format!("sandbox lock busy for {name}"),
        }
    })?;
    let sandbox = build_sandbox(&name, config, cancel, &|progress| {
        on_progress(&progress.message);
    })
    .await?;
    if let Err(error) = guest_boot::seed(&sandbox, &config.mounts.identity, settings, cancel).await
    {
        let _ = sandbox.destroy().await;
        return Err(error);
    }
    Ok((sandbox, instance_lock))
}

fn sandbox_name(session_id: &str) -> String {
    let pid = std::process::id();
    let mut name = format!(
        "lh-{pid}-{}",
        session_id.to_ascii_lowercase().replace('_', "-")
    );
    name.retain(|c| c.is_ascii_alphanumeric() || c == '-');
    name.truncate(60);
    while name.ends_with('-') {
        name.pop();
    }
    name
}

async fn build_sandbox(
    name: &str,
    config: &GuestConfig,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&SandboxProgress) + Send + Sync),
) -> Result<Sandbox, SandboxError> {
    let mut builder = Sandbox::builder(name)
        .image(config.image.as_str())
        .cpus(config.cpus)
        .memory(config.memory_mb)
        .root_disk(config.disk_mb)
        .ephemeral(true)
        .replace();
    if let Some(workspace) = config.mounts.binds.first() {
        builder = builder.workdir(workspace.guest.display().to_string());
    }
    let (uid, gid) = (config.mounts.identity.uid, config.mounts.identity.gid);
    for bind in &config.mounts.binds {
        let host = bind.host.clone();
        let read_only = bind.read_only;
        builder = builder.volume(bind.guest.display().to_string(), move |mount| {
            let mount = mount.bind(host).owner(uid, gid);
            if read_only { mount.readonly() } else { mount }
        });
    }
    for tmp in &config.mounts.tmpfs {
        let size = tmp.size_mb;
        builder = builder.volume(tmp.guest.clone(), move |mount| mount.tmpfs().size(size));
    }
    let egress = config.egress.clone();
    let policy = if config.open_network {
        NetworkPolicy::builder()
            .default_allow()
            .egress(|rule| {
                rule.deny_loopback();
                rule.deny_meta()
            })
            .build()
    } else {
        NetworkPolicy::builder()
            .default_deny()
            .egress(|rule| {
                rule.deny_loopback();
                rule.deny_private();
                rule.deny_link_local();
                rule.deny_meta();
                rule.allow_domains(egress)
            })
            .build()
    }
    .map_err(|error| SandboxError::BootFailed {
        detail: error.to_string(),
    })?;
    builder = builder
        .network(|network| network.policy(policy))
        .intercept_tls();
    create_with_cancellation(builder, cancel, TEXT_PROGRESS_INTERVAL, on_progress).await
}

pub(super) async fn create_with_cancellation(
    builder: microsandbox::sandbox::SandboxBuilder,
    cancel: &CancellationToken,
    min_interval: Duration,
    on_progress: &(dyn Fn(&SandboxProgress) + Send + Sync),
) -> Result<Sandbox, SandboxError> {
    if cancel.is_cancelled() {
        return Err(SandboxError::Interrupted);
    }
    let (mut progress, mut task) =
        builder
            .create_with_progress()
            .map_err(|error| SandboxError::BootFailed {
                detail: error.to_string(),
            })?;
    let mut tracker = ProgressTracker::new();
    let mut progress_open = true;
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                match tokio::time::timeout(Duration::from_secs(5), &mut task).await {
                    Ok(Ok(Ok(sandbox))) => {
                        let _ = sandbox.destroy().await;
                    }
                    Ok(_) => {}
                    Err(_) => {
                        task.abort();
                    }
                }
                return Err(SandboxError::Interrupted);
            }
            event = progress.recv(), if progress_open => {
                match event {
                    Some(event) => {
                        if let Some(update) = tracker.track_event(event, min_interval) {
                            on_progress(&update);
                        }
                    }
                    None => progress_open = false,
                }
            }
            result = &mut task => {
                return match result {
                    Ok(Ok(sandbox)) => Ok(sandbox),
                    Ok(Err(error)) => Err(SandboxError::BootFailed {
                        detail: error.to_string(),
                    }),
                    Err(error) => Err(SandboxError::BootFailed {
                        detail: error.to_string(),
                    }),
                };
            }
        }
    }
}
