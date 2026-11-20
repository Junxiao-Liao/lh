//! Resolved sandbox settings and the pure guest-config assembly. The
//! supervisor compares a desired `GuestConfig` against the applied one to
//! decide whether a recreate is needed; the access range is what the status
//! line summarizes and `/config` shows in full.

use std::path::{Path, PathBuf};

use crate::configuration::{Configuration, ConfigurationKey};
use crate::tools::{ApprovalMode, ApprovalModeKey};

use super::keys::{
    DEFAULT_IMAGE, SandboxCpusKey, SandboxDiskMbKey, SandboxEgressKey, SandboxGitEmailKey,
    SandboxGitNameKey, SandboxImageKey, SandboxMemoryMbKey,
};
use super::mount_plan::{GuestIdentity, MountPlan, plan};

/// The resolved sandbox settings the supervisor applies to a guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxSettings {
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
    pub fn resolve(configuration: &Configuration) -> Self {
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
                .unwrap_or(2),
            memory_mb: configuration
                .resolved_text(SandboxMemoryMbKey::NAME)
                .and_then(SandboxMemoryMbKey::parse)
                .unwrap_or(2048),
            disk_mb: configuration
                .resolved_text(SandboxDiskMbKey::NAME)
                .and_then(SandboxDiskMbKey::parse)
                .unwrap_or(4096),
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

/// The full desired guest state. Equality is the recreate trigger: any change
/// to the image, mounts, allowlist or limits produces a new config.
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

/// Assemble the desired guest config from settings, the workspace, the granted
/// read paths, the harness-write flag and the egress allowlist (configuration
/// hosts plus stored and once-approved grants).
pub fn guest_config(
    settings: &SandboxSettings,
    workspace_root: &Path,
    granted_paths: &[PathBuf],
    harness_write: bool,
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
            workspace_root,
            granted_paths,
            harness_write,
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

/// What the guest may reach, for the status line and `/config`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRange {
    pub workspace: PathBuf,
    pub harness_writable: bool,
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
            harness_writable: config
                .mounts
                .binds
                .iter()
                .find(|bind| bind.guest.ends_with(".agents"))
                .is_some_and(|bind| !bind.read_only),
            host_paths: config
                .mounts
                .binds
                .iter()
                .filter(|bind| bind.read_only && !bind.guest.ends_with(".agents"))
                .map(|bind| bind.guest.clone())
                .collect(),
            egress: config.egress.clone(),
            cpus: config.cpus,
            memory_mb: config.memory_mb,
            disk_mb: config.disk_mb,
            open_network: config.open_network,
        }
    }

    /// A compact status-line summary of the range beyond the workspace.
    pub fn summary(&self) -> String {
        if self.open_network {
            return format!("ws+{}p net:open", self.host_paths.len());
        }
        format!(
            "ws+{}p net+{}h",
            self.host_paths.len(),
            self.egress.len()
        )
    }

    /// The full access range, one line per part, for `/config`.
    pub fn full_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("workspace: {} (read-write)", self.workspace.display()),
            format!(
                "harness state: .agents/ ({})",
                if self.harness_writable {
                    "writable"
                } else {
                    "read-only"
                }
            ),
        ];
        if self.host_paths.is_empty() {
            lines.push("host paths: none".to_owned());
        } else {
            for path in &self.host_paths {
                lines.push(format!("host path: {} (read-only)", path.display()));
            }
        }
        if self.open_network {
            lines.push("network: open (yolo)".to_owned());
        } else if self.egress.is_empty() {
            lines.push("network: deny all".to_owned());
        } else {
            lines.push(format!("network: {}", self.egress.join(", ")));
        }
        lines.push("credentials: none in guest".to_owned());
        lines.push(format!(
            "limits: {} cpus, {} MiB memory, {} MiB disk",
            self.cpus, self.memory_mb, self.disk_mb
        ));
        lines
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn settings() -> SandboxSettings {
        SandboxSettings {
            image: DEFAULT_IMAGE.to_owned(),
            egress: vec!["example.com".to_owned()],
            cpus: 2,
            memory_mb: 2048,
            disk_mb: 4096,
            git_name: String::new(),
            git_email: String::new(),
            open_network: false,
        }
    }

    fn identity() -> GuestIdentity {
        GuestIdentity {
            user: "dev".to_owned(),
            home: "/home/dev".to_owned(),
            uid: 1000,
            gid: 1000,
        }
    }

    #[test]
    fn the_allowlist_merges_configuration_and_grants_without_duplicates() {
        let config = guest_config(
            &settings(),
            Path::new("/work"),
            &[],
            false,
            &["api.github.com".to_owned(), "example.com".to_owned()],
            &identity(),
        );
        assert_eq!(config.egress, ["api.github.com", "example.com"]);
    }

    #[test]
    fn a_changed_grant_or_limit_changes_the_config() {
        let base = guest_config(&settings(), Path::new("/work"), &[], false, &[], &identity());
        let with_path = guest_config(
            &settings(),
            Path::new("/work"),
            &[PathBuf::from("/etc/hosts")],
            false,
            &[],
            &identity(),
        );
        assert_ne!(base, with_path);
        let mut bigger = settings();
        bigger.memory_mb = 4096;
        let more_memory = guest_config(&bigger, Path::new("/work"), &[], false, &[], &identity());
        assert_ne!(base, more_memory);
    }

    #[test]
    fn the_access_range_summarizes_paths_and_hosts() {
        let config = guest_config(
            &settings(),
            Path::new("/work"),
            &[PathBuf::from("/etc/hosts")],
            false,
            &["api.github.com".to_owned()],
            &identity(),
        );
        let range = AccessRange::from_config(&config, Path::new("/work"));
        assert_eq!(range.host_paths, [PathBuf::from("/etc/hosts")]);
        assert!(!range.harness_writable);
        assert_eq!(range.summary(), "ws+1p net+2h");
    }

    #[test]
    fn yolo_opens_the_network_range_and_triggers_a_recreate() {
        let closed = guest_config(&settings(), Path::new("/work"), &[], false, &[], &identity());
        let mut open_settings = settings();
        open_settings.open_network = true;
        let open = guest_config(&open_settings, Path::new("/work"), &[], false, &[], &identity());
        assert!(open.open_network);
        assert_ne!(closed, open);
        let range = AccessRange::from_config(&open, Path::new("/work"));
        assert_eq!(range.summary(), "ws+0p net:open");
        assert!(range.full_lines().contains(&"network: open (yolo)".to_owned()));
    }
}