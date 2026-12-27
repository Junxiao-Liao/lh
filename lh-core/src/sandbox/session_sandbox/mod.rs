mod boot;
mod directory_masks;
mod guest_owner;
mod guests;
mod session_access;

use std::{path::PathBuf, sync::Arc};

use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    sandbox::{
        access_grants::AccessGrants, error::SandboxError, mount_plan::GuestIdentity,
        private_directories::lh_directories, settings::AccessRange,
    },
    session_debug_log::SessionDebugLog,
};

pub(in crate::sandbox) use self::boot::{
    create_with_cancellation, is_pid_tagged_sandbox_name, lock_sandbox, remove_sandbox_lock_file,
};
pub(in crate::sandbox) use self::guests::Guest;
use self::{
    guest_owner::{GuestOwner, Request},
    guests::Guests,
    session_access::SessionAccess,
};

pub(crate) struct SessionSandbox {
    access: Arc<SessionAccess>,
    requests: mpsc::UnboundedSender<Request>,
    last_range: watch::Receiver<Option<AccessRange>>,
}

impl SessionSandbox {
    pub(crate) fn new(
        workspace_root: PathBuf,
        session_id: String,
        cache_dir: PathBuf,
        configuration: SharedConfiguration,
        grants: Arc<dyn AccessGrants>,
        debug_log: Arc<SessionDebugLog>,
    ) -> Self {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
        let (uid, gid) = super::host_ids::current_uid_gid();
        let identity = GuestIdentity {
            home: format!("/home/{user}"),
            user,
            uid,
            gid,
        };
        let access = Arc::new(SessionAccess {
            workspace_root,
            private_directories: lh_directories(),
            identity,
            configuration,
            grants,
            turn_settings: Mutex::new(None),
        });
        let (range, last_range) = watch::channel(None);
        let (requests, received) = mpsc::unbounded_channel();
        let owner = GuestOwner {
            session_id,
            cache_dir,
            access: Arc::clone(&access),
            guests: Guests::default(),
            once_hosts: Vec::new(),
            range,
            debug_log,
        };
        tokio::spawn(owner.answer_requests(received));
        Self {
            access,
            requests,
            last_range,
        }
    }

    pub(crate) async fn begin_turn(&self) {
        self.access.begin_turn().await;
    }

    pub(crate) async fn end_turn(&self) {
        self.access.end_turn().await;
    }

    pub(crate) fn end_turn_best_effort(&self) {
        self.access.end_turn_best_effort();
    }

    pub(crate) fn host_user(&self) -> &str {
        &self.access.identity.user
    }

    pub(in crate::sandbox) async fn guest(
        &self,
        cancel: &CancellationToken,
        on_progress: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Guest, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        if self.access.workspace_is_private() {
            return Err(SandboxError::WorkspaceInsideState {
                workspace: self.access.workspace_root.clone(),
            });
        }
        let (progress, mut messages) = mpsc::unbounded_channel();
        let (reply, mut guest) = oneshot::channel();
        drop(self.requests.send(Request::Guest {
            cancel: cancel.clone(),
            progress,
            reply,
        }));
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(SandboxError::Interrupted),
                Some(message) = messages.recv() => on_progress(&message),
                guest = &mut guest => return guest.unwrap_or_else(|closed| {
                    Err(SandboxError::BootFailed {
                        detail: closed.to_string(),
                    })
                }),
            }
        }
    }

    pub(crate) fn allow_hosts_once(&self, hosts: Vec<String>) {
        drop(self.requests.send(Request::AllowHostsOnce(hosts)));
    }

    pub(in crate::sandbox) fn end_command(&self, guest: Guest) {
        drop(guest);
        drop(self.requests.send(Request::RemoveUnusedGuests));
    }

    pub(in crate::sandbox) async fn invalidate(&self, guest: &Guest) {
        self.ask(|reply| Request::RemoveLostGuest(guest.commands(), reply))
            .await;
    }

    pub(crate) async fn stop(&self) {
        self.ask(Request::Stop).await;
    }

    async fn ask<T: Default>(&self, request: impl FnOnce(oneshot::Sender<T>) -> Request) -> T {
        let (reply, answer) = oneshot::channel();
        drop(self.requests.send(request(reply)));
        answer.await.unwrap_or_default()
    }

    pub(crate) fn cached_range(&self) -> Option<AccessRange> {
        self.last_range.borrow().clone()
    }

    pub(crate) async fn access_range(&self) -> AccessRange {
        let once_hosts = self.ask(Request::HostsAllowedOnce).await;
        let (_, _, full) = self.access.build_configs(&once_hosts).await;
        self.access.range(&full)
    }
}
