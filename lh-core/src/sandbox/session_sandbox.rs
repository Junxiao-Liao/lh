//! The per-session sandbox supervisor. One guest VM serves the session; it
//! starts lazily on the first tool call and is recreated when the desired
//! config (image, mounts, allowlist, limits) changes. A base-config change
//! drops once-scoped grants; a once-grant change recreates keeping them. The
//! VM is stopped on session end or interrupt, and a detected death invalidates
//! the handle so the next call starts fresh. Creation replaces any prior
//! sandbox of the same name; TLS is intercepted so the strict egress policy
//! can inspect HTTPS authorities (the guest agent trusts the gateway CA).

use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use microsandbox::{NetworkPolicy, Sandbox};
use tokio::sync::Mutex;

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
    settings::{AccessRange, GuestConfig, SandboxSettings, guest_config},
};

#[derive(Clone, Default, PartialEq, Eq)]
struct OnceSet {
    paths: Vec<PathBuf>,
    hosts: Vec<String>,
    harness_write: bool,
}

struct GuestState {
    sandbox: Sandbox,
    base: GuestConfig,
    full: GuestConfig,
}

pub struct SessionSandbox {
    workspace_root: PathBuf,
    session_id: String,
    cache_dir: PathBuf,
    identity: GuestIdentity,
    configuration: SharedConfiguration,
    grants: Arc<dyn AccessGrants>,
    state: Mutex<Option<GuestState>>,
    once: Mutex<OnceSet>,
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
        let identity = GuestIdentity {
            home: format!("/home/{user}"),
            user,
            uid: host_id("-u").unwrap_or(1000),
            gid: host_id("-g").unwrap_or(1000),
        };
        Self {
            workspace_root,
            session_id,
            cache_dir,
            identity,
            configuration,
            grants,
            state: Mutex::new(None),
            once: Mutex::new(OnceSet::default()),
            last_range: RwLock::new(None),
            turn_settings: Mutex::new(None),
            debug_log: SessionDebugLog::noop(),
        }
    }

    pub fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    /// Snapshot the configuration at a turn boundary so the whole turn uses a
    /// consistent guest config; a mid-turn `/config` write applies next turn.
    pub async fn begin_turn(&self) {
        *self.turn_settings.lock().await =
            Some(SandboxSettings::resolve(&self.configuration.get()));
    }

    /// Release the turn snapshot so idle reads see live configuration.
    pub async fn end_turn(&self) {
        *self.turn_settings.lock().await = None;
    }

    async fn settings(&self) -> SandboxSettings {
        match self.turn_settings.lock().await.clone() {
            Some(settings) => settings,
            None => SandboxSettings::resolve(&self.configuration.get()),
        }
    }

    /// The guest user name, matching the host user.
    pub fn host_user(&self) -> &str {
        &self.identity.user
    }

    /// The host-matching guest identity, including the numeric ids.
    pub fn identity(&self) -> &GuestIdentity {
        &self.identity
    }

    /// Ensure the guest is running with the current desired config and return
    /// a handle to it.
    pub async fn guest(&self) -> Result<Sandbox, SandboxError> {
        let mut state = self.state.lock().await;
        let mut once = self.once.lock().await;
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_harness_write = self.grants.harness_write().await;
        let stored_egress = self.grants.egress_hosts().await;
        let base = guest_config(
            &settings,
            &self.workspace_root,
            &stored_paths,
            stored_harness_write,
            &stored_egress,
            &self.identity,
        );
        let mut full_paths = stored_paths.clone();
        full_paths.extend(once.paths.iter().cloned());
        let mut full_egress = stored_egress.clone();
        full_egress.extend(once.hosts.iter().cloned());
        let full = guest_config(
            &settings,
            &self.workspace_root,
            &full_paths,
            stored_harness_write || once.harness_write,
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
        let base_changed = state.as_ref().is_none_or(|current| current.base != base);
        let config = if base_changed {
            once.paths.clear();
            once.hosts.clear();
            once.harness_write = false;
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
            let _ = old.sandbox.stop().await;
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
        let sandbox = match start_guest(&self.cache_dir, &self.session_id, &config, &settings).await
        {
            Ok(sandbox) => sandbox,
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
        let applied_full = if base_changed { base.clone() } else { full.clone() };
        *state = Some(GuestState {
            sandbox: sandbox.clone(),
            base,
            full: applied_full,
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

    /// Widen the range with once-scoped read paths until the next base change.
    pub async fn grant_once_paths(&self, paths: &[PathBuf]) {
        let mut once = self.once.lock().await;
        for path in paths {
            if !once.paths.contains(path) {
                once.paths.push(path.clone());
            }
        }
    }

    /// Widen the allowlist with once-scoped hosts until the next base change.
    pub async fn grant_once_hosts(&self, hosts: &[String]) {
        let mut once = self.once.lock().await;
        for host in hosts {
            if !once.hosts.contains(host) {
                once.hosts.push(host.clone());
            }
        }
    }

    /// Make `.agents/` writable for a once-scoped harness-state write.
    pub async fn grant_once_harness_write(&self) {
        self.once.lock().await.harness_write = true;
    }

    /// The workspace root, for deciding whether a path is already mounted.
    pub fn workspace_root(&self) -> &std::path::Path {
        &self.workspace_root
    }

    /// Drop the handle after a detected VM death so the next call recreates.
    pub async fn invalidate(&self) {
        let mut state = self.state.lock().await;
        if state.take().is_some() {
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

    /// Stop the guest (session end or interrupt). No descendant survives.
    pub async fn stop(&self) {
        let mut state = self.state.lock().await;
        if let Some(current) = state.take() {
            let _ = current.sandbox.stop().await;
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
        let mut once = self.once.lock().await;
        once.paths.clear();
        once.hosts.clear();
        once.harness_write = false;
    }

    /// The last applied range, for the status line. `None` before first use.
    pub fn cached_range(&self) -> Option<AccessRange> {
        self.last_range
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The current desired range, for `/config`, whether or not the VM is up.
    pub async fn access_range(&self) -> AccessRange {
        let settings = self.settings().await;
        let stored_paths = self.grants.readable_paths().await;
        let stored_harness_write = self.grants.harness_write().await;
        let stored_egress = self.grants.egress_hosts().await;
        let once = self.once.lock().await.clone();
        let mut paths = stored_paths;
        paths.extend(once.paths.iter().cloned());
        let mut egress = stored_egress;
        egress.extend(once.hosts.iter().cloned());
        let config = guest_config(
            &settings,
            &self.workspace_root,
            &paths,
            stored_harness_write || once.harness_write,
            &egress,
            &self.identity,
        );
        AccessRange::from_config(&config, &self.workspace_root)
    }

    fn set_range(&self, config: &GuestConfig) {
        let range = AccessRange::from_config(config, &self.workspace_root);
        *self.last_range.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(range);
    }
}

async fn start_guest(
    cache_dir: &std::path::Path,
    session_id: &str,
    config: &GuestConfig,
    settings: &SandboxSettings,
) -> Result<Sandbox, SandboxError> {
    super::runtime::ensure_backend(cache_dir).await?;
    let sandbox = build_sandbox(&sandbox_name(session_id), config).await?;
    guest_boot::seed(&sandbox, &config.mounts.identity, settings).await?;
    Ok(sandbox)
}

fn sandbox_name(session_id: &str) -> String {
    let mut name = format!("lh-{}", session_id.to_ascii_lowercase().replace('_', "-"));
    name.retain(|c| c.is_ascii_alphanumeric() || c == '-');
    name.truncate(60);
    while name.ends_with('-') {
        name.pop();
    }
    name
}

fn host_id(flag: &str) -> Option<u32> {
    let output = std::process::Command::new("id").arg(flag).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().parse().ok())?
}

async fn build_sandbox(name: &str, config: &GuestConfig) -> Result<Sandbox, SandboxError> {
    let mut builder = Sandbox::builder(name)
        .image(config.image.as_str())
        .cpus(config.cpus)
        .memory(config.memory_mb)
        .root_disk(config.disk_mb)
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
    builder
        .create()
        .await
        .map_err(|error| SandboxError::BootFailed {
            detail: error.to_string(),
        })
}