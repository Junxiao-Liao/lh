use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};

use fs4::fs_std::FileExt;
use microsandbox::{NetworkPolicy, Sandbox, sandbox::SecurityProfile};
use tokio_util::sync::CancellationToken;

use crate::sandbox::{
    error::SandboxError,
    guest_boot,
    progress::{ProgressTracker, SandboxProgress, TEXT_PROGRESS_INTERVAL},
    runtime,
    settings::{GuestConfig, SandboxSettings},
};
use crate::store::ACTIVE_SANDBOXES_DIRECTORY;

use super::directory_masks;

const MASK_SIZE_MB: u32 = 1;

pub(in crate::sandbox) struct SandboxInstanceLock {
    path: PathBuf,
    file: Option<File>,
}

impl SandboxInstanceLock {
    pub(in crate::sandbox) fn try_acquire(cache_dir: &Path, name: &str) -> Option<Self> {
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

pub(in crate::sandbox) fn active_sandboxes_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join(ACTIVE_SANDBOXES_DIRECTORY)
}

pub(in crate::sandbox) fn remove_sandbox_lock_file(cache_dir: &Path, name: &str) {
    let _ = fs::remove_file(active_sandboxes_dir(cache_dir).join(format!("{name}.lock")));
}

pub(in crate::sandbox) fn is_pid_tagged_sandbox_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("lh-") else {
        return false;
    };
    let Some((pid, tail)) = rest.split_once('-') else {
        return false;
    };
    !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()) && !tail.is_empty()
}

pub(super) async fn start_guest(
    cache_dir: &std::path::Path,
    session_id: &str,
    config: &GuestConfig,
    settings: &SandboxSettings,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&str) + Send + Sync),
) -> Result<(Sandbox, SandboxInstanceLock), SandboxError> {
    let name = sandbox_name(session_id);
    let instance_lock = SandboxInstanceLock::try_acquire(cache_dir, &name).ok_or_else(|| {
        SandboxError::BootFailed {
            detail: format!("sandbox lock busy for {name}"),
        }
    })?;
    Box::pin(runtime::ensure_backend(cache_dir, cancel, &|progress| {
        on_progress(&progress.message);
    }))
    .await?;
    directory_masks::create_host_directories(&config.mounts.masks)?;
    let sandbox = Box::pin(build_sandbox(&name, config, cancel, &|progress| {
        on_progress(&progress.message);
    }))
    .await?;
    let prepared = async {
        directory_masks::verify(&sandbox, &config.mounts.masks, cancel).await?;
        guest_boot::seed(&sandbox, &config.mounts.identity, settings, cancel).await
    }
    .await;
    if let Err(error) = prepared {
        let _ = Box::pin(sandbox.destroy()).await;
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
    for mask in &config.mounts.masks {
        builder = builder.volume(mask.guest.display().to_string(), |mount| {
            mount.tmpfs().size(MASK_SIZE_MB).readonly()
        });
    }
    if !config.mounts.masks.is_empty() {
        builder = builder.security(SecurityProfile::Restricted);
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
    Box::pin(create_with_cancellation(
        builder,
        cancel,
        TEXT_PROGRESS_INTERVAL,
        on_progress,
    ))
    .await
}

pub(in crate::sandbox) async fn create_with_cancellation(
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
                        let _ = Box::pin(sandbox.destroy()).await;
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
