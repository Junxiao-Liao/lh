use std::{sync::Arc, time::Duration};

use futures_util::FutureExt as _;
use microsandbox::Sandbox;
use rust_i18n::t;

use crate::{
    sandbox::{
        settings::GuestConfig,
        strings::{NEW_GUEST, NEW_GUEST_BESIDE_OLD},
    },
    store::LockFile,
};

const DROP_REMEMBERED_FILES: &str = "echo 2 > /proc/sys/vm/drop_caches";
const LONGEST_TIME_TO_DROP_THEM: Duration = Duration::from_secs(10);

pub(super) type RunningCommands = Arc<()>;

pub(in crate::sandbox) struct Guest {
    pub sandbox: Sandbox,
    pub hosts_of_limited_network: Option<Vec<String>>,
    pub notice: Option<String>,
    commands: RunningCommands,
}

pub(super) struct RunningGuest {
    pub sandbox: Sandbox,
    pub base: GuestConfig,
    pub full: GuestConfig,
    pub commands: RunningCommands,
    pub _lock: LockFile,
}

#[derive(Default)]
pub(super) struct Guests {
    pub current: Option<RunningGuest>,
    replaced: Vec<RunningGuest>,
    started: u32,
}

impl Guest {
    pub(super) fn commands(&self) -> RunningCommands {
        Arc::clone(&self.commands)
    }
}

impl RunningGuest {
    pub(super) fn for_a_command(&self, notice: Option<String>) -> Guest {
        Guest {
            sandbox: self.sandbox.clone(),
            hosts_of_limited_network: (!self.full.open_network).then(|| self.full.egress.clone()),
            notice,
            commands: Arc::clone(&self.commands),
        }
    }

    pub(super) async fn look_at_files_anew(&self) -> Result<(), String> {
        let output = self
            .sandbox
            .exec_with("bash", |exec| {
                exec.args(["-c", DROP_REMEMBERED_FILES])
                    .user("root")
                    .timeout(LONGEST_TIME_TO_DROP_THEM)
            })
            .boxed()
            .await
            .map_err(|error| error.to_string())?;
        if output.status().success {
            Ok(())
        } else {
            Err(output.stderr().unwrap_or_default())
        }
    }

    fn runs_commands(&self) -> bool {
        Arc::strong_count(&self.commands) > 1
    }

    pub(super) async fn destroy(self) {
        let _ = self.sandbox.destroy().boxed().await;
    }
}

impl Guests {
    pub(super) fn number_of_the_next(&self) -> u32 {
        self.started
    }

    pub(super) fn start_with(&mut self, guest: RunningGuest) -> Guest {
        let notice = match (self.started, self.replaced.is_empty()) {
            (0, _) => None,
            (_, true) => Some(t!(NEW_GUEST).to_string()),
            (_, false) => Some(t!(NEW_GUEST_BESIDE_OLD).to_string()),
        };
        self.started += 1;
        let for_a_command = guest.for_a_command(notice);
        self.current = Some(guest);
        for_a_command
    }

    pub(super) fn replace_current(&mut self, allowed: &GuestConfig) -> Vec<RunningGuest> {
        self.replaced.extend(self.current.take());
        self.remove_replaced(|guest| {
            !guest.runs_commands() || !allowed.allows_everything_of(&guest.base)
        })
    }

    pub(super) fn remove_unused(&mut self) -> Vec<RunningGuest> {
        self.remove_replaced(|guest| !guest.runs_commands())
    }

    pub(super) fn remove(&mut self, lost: &RunningCommands) -> Vec<RunningGuest> {
        let is_lost = |guest: &RunningGuest| Arc::ptr_eq(&guest.commands, lost);
        let current = self.current.take_if(|guest| is_lost(guest));
        let mut removed = self.remove_replaced(is_lost);
        removed.extend(current);
        removed
    }

    pub(super) fn remove_all(&mut self) -> Vec<RunningGuest> {
        self.replaced.drain(..).chain(self.current.take()).collect()
    }

    fn remove_replaced(&mut self, is_removed: impl Fn(&RunningGuest) -> bool) -> Vec<RunningGuest> {
        let (removed, kept) = std::mem::take(&mut self.replaced)
            .into_iter()
            .partition(is_removed);
        self.replaced = kept;
        removed
    }
}
