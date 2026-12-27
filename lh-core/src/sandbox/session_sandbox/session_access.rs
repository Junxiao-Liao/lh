use std::{path::PathBuf, sync::Arc};

use tokio::sync::Mutex;

use crate::{
    configuration::SharedConfiguration,
    sandbox::{
        access_grants::AccessGrants,
        mount_plan::GuestIdentity,
        private_directories::is_private,
        settings::{AccessRange, GuestConfig, GuestDirectories, SandboxSettings, guest_config},
    },
};

pub(super) struct SessionAccess {
    pub(super) workspace_root: PathBuf,
    pub(super) private_directories: Vec<PathBuf>,
    pub(super) identity: GuestIdentity,
    pub(super) configuration: SharedConfiguration,
    pub(super) grants: Arc<dyn AccessGrants>,
    pub(super) turn_settings: Mutex<Option<SandboxSettings>>,
}

impl SessionAccess {
    pub(super) async fn begin_turn(&self) {
        *self.turn_settings.lock().await =
            Some(SandboxSettings::resolve(&self.configuration.get()));
    }

    pub(super) async fn end_turn(&self) {
        *self.turn_settings.lock().await = None;
    }

    pub(super) fn end_turn_best_effort(&self) {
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

    pub(super) fn workspace_is_private(&self) -> bool {
        is_private(&self.workspace_root, &self.private_directories)
    }

    fn directories<'a>(&'a self, granted_paths: &'a [PathBuf]) -> GuestDirectories<'a> {
        GuestDirectories {
            workspace_root: &self.workspace_root,
            granted_paths,
            private_directories: &self.private_directories,
        }
    }

    pub(super) async fn build_configs(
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

    pub(super) fn range(&self, config: &GuestConfig) -> AccessRange {
        AccessRange::from_config(config, &self.workspace_root)
    }
}
