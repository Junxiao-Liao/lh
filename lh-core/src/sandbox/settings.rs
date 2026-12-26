use rust_i18n::t;
use std::path::{Path, PathBuf};

use crate::configuration::{Configuration, ConfigurationKey};
use crate::tools::{ApprovalMode, ApprovalModeKey};

use super::host_resources::{default_cpus, default_memory_mb};
use super::keys::{
    DEFAULT_IMAGE, SandboxCpusKey, SandboxDiskMbKey, SandboxEgressKey, SandboxGitEmailKey,
    SandboxGitNameKey, SandboxImageKey, SandboxMemoryMbKey,
};
use super::mount_plan::{GuestIdentity, MountPlan, plan};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SandboxSettings {
    pub image: String,
    pub egress: Vec<String>,
    pub cpus: u8,
    pub memory_mb: u32,
    pub disk_mb: u32,
    pub git_name: String,
    pub git_email: String,
    pub open_network: bool,
}

impl SandboxSettings {
    pub(super) fn resolve(configuration: &Configuration) -> Self {
        Self {
            image: configuration
                .resolved_text(SandboxImageKey::NAME)
                .and_then(SandboxImageKey::parse)
                .unwrap_or_else(|| DEFAULT_IMAGE.to_owned()),
            egress: configuration
                .resolved_text(SandboxEgressKey::NAME)
                .and_then(SandboxEgressKey::parse)
                .unwrap_or_default(),
            cpus: configuration
                .resolved_text(SandboxCpusKey::NAME)
                .and_then(SandboxCpusKey::parse)
                .unwrap_or_else(default_cpus),
            memory_mb: configuration
                .source(SandboxMemoryMbKey::NAME)
                .and_then(|_| configuration.resolved_text(SandboxMemoryMbKey::NAME))
                .and_then(SandboxMemoryMbKey::parse)
                .unwrap_or_else(default_memory_mb),
            disk_mb: configuration
                .resolved_text(SandboxDiskMbKey::NAME)
                .and_then(SandboxDiskMbKey::parse)
                .unwrap_or(65536),
            git_name: configuration
                .resolved_text(SandboxGitNameKey::NAME)
                .unwrap_or("")
                .to_owned(),
            git_email: configuration
                .resolved_text(SandboxGitEmailKey::NAME)
                .unwrap_or("")
                .to_owned(),
            open_network: ApprovalModeKey::resolve(configuration) == ApprovalMode::Yolo,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestConfig {
    pub image: String,
    pub mounts: MountPlan,
    pub egress: Vec<String>,
    pub cpus: u8,
    pub memory_mb: u32,
    pub disk_mb: u32,
    pub open_network: bool,
}

impl GuestConfig {
    pub(super) fn allows_everything_of(&self, other: &Self) -> bool {
        let same_network = self.open_network
            || (!other.open_network && other.egress.iter().all(|host| self.egress.contains(host)));
        let same_directories = other
            .mounts
            .binds
            .iter()
            .all(|bind| self.mounts.binds.contains(bind));
        same_network && same_directories
    }
}

pub(super) struct GuestDirectories<'a> {
    pub workspace_root: &'a Path,
    pub granted_paths: &'a [PathBuf],
    pub private_directories: &'a [PathBuf],
}

pub(super) fn guest_config(
    settings: &SandboxSettings,
    directories: &GuestDirectories<'_>,
    egress_grants: &[String],
    identity: &GuestIdentity,
) -> GuestConfig {
    let mut egress = settings.egress.clone();
    egress.extend(egress_grants.iter().cloned());
    egress.sort();
    egress.dedup();
    GuestConfig {
        image: settings.image.clone(),
        mounts: plan(
            directories.workspace_root,
            directories.granted_paths,
            directories.private_directories,
            settings.memory_mb,
            identity.clone(),
        ),
        egress,
        cpus: settings.cpus,
        memory_mb: settings.memory_mb,
        disk_mb: settings.disk_mb,
        open_network: settings.open_network,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRange {
    pub workspace: PathBuf,
    pub host_paths: Vec<PathBuf>,
    pub egress: Vec<String>,
    pub cpus: u8,
    pub memory_mb: u32,
    pub disk_mb: u32,
    pub open_network: bool,
}

impl AccessRange {
    pub fn from_config(config: &GuestConfig, workspace: &Path) -> Self {
        Self {
            workspace: workspace.to_path_buf(),
            host_paths: config
                .mounts
                .binds
                .iter()
                .filter(|bind| bind.read_only)
                .map(|bind| bind.guest.clone())
                .collect(),
            egress: config.egress.clone(),
            cpus: config.cpus,
            memory_mb: config.memory_mb,
            disk_mb: config.disk_mb,
            open_network: config.open_network,
        }
    }

    pub fn summary(&self) -> String {
        if self.open_network {
            return t!(
                crate::sandbox::strings::SETTINGS_COMPACT_OPEN,
                paths = self.host_paths.len().to_string()
            )
            .to_string();
        }
        t!(
            crate::sandbox::strings::SETTINGS_COMPACT,
            paths = self.host_paths.len().to_string(),
            hosts = self.egress.len().to_string()
        )
        .to_string()
    }

    pub fn full_lines(&self) -> Vec<String> {
        let mut lines = vec![
            t!(
                crate::sandbox::strings::SETTINGS_WORKSPACE,
                path = self.workspace.display().to_string()
            )
            .to_string(),
            t!(crate::sandbox::strings::SETTINGS_HARNESS).to_string(),
        ];
        if self.host_paths.is_empty() {
            lines.push(t!(crate::sandbox::strings::SETTINGS_HOST_PATHS_NONE).to_string());
        } else {
            for path in &self.host_paths {
                lines.push(
                    t!(
                        crate::sandbox::strings::SETTINGS_HOST_PATH,
                        path = path.display().to_string()
                    )
                    .to_string(),
                );
            }
        }
        if self.open_network {
            lines.push(t!(crate::sandbox::strings::SETTINGS_NETWORK_OPEN).to_string());
        } else if self.egress.is_empty() {
            lines.push(t!(crate::sandbox::strings::SETTINGS_NETWORK_DENY).to_string());
        } else {
            lines.push(
                t!(
                    crate::sandbox::strings::SETTINGS_NETWORK_HOSTS,
                    hosts = self.egress.join(", ")
                )
                .to_string(),
            );
        }
        lines.push(t!(crate::sandbox::strings::SETTINGS_CREDENTIALS).to_string());
        lines.push(
            t!(
                crate::sandbox::strings::SETTINGS_LIMITS,
                cpus = self.cpus.to_string(),
                memory = self.memory_mb.to_string(),
                disk = self.disk_mb.to_string()
            )
            .to_string(),
        );
        lines
    }
}
