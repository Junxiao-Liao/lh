use std::{path::PathBuf, sync::Arc};

use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::{
    diagnostics::ErrorRecord,
    sandbox::{error::SandboxError, settings::AccessRange},
};

use super::{
    boot::{sandbox_name, start_guest},
    guests::{Guest, Guests, RunningCommands, RunningGuest},
    session_access::SessionAccess,
};

pub(super) enum Request {
    Guest {
        cancel: CancellationToken,
        progress: mpsc::UnboundedSender<String>,
        reply: oneshot::Sender<Result<Guest, SandboxError>>,
    },
    AllowHostsOnce(Vec<String>),
    HostsAllowedOnce(oneshot::Sender<Vec<String>>),
    RemoveUnusedGuests,
    RemoveLostGuest(RunningCommands, oneshot::Sender<()>),
    Stop(oneshot::Sender<()>),
}

pub(super) struct GuestOwner {
    pub(super) session_id: String,
    pub(super) cache_dir: PathBuf,
    pub(super) access: Arc<SessionAccess>,
    pub(super) guests: Guests,
    pub(super) once_hosts: Vec<String>,
    pub(super) range: watch::Sender<Option<AccessRange>>,
}

impl GuestOwner {
    pub(super) async fn answer_requests(mut self, mut received: mpsc::UnboundedReceiver<Request>) {
        while let Some(request) = received.recv().await {
            self.answer(request).await;
        }
        for guest in self.guests.remove_all() {
            Box::pin(guest.destroy()).await;
        }
    }

    async fn answer(&mut self, request: Request) {
        match request {
            Request::Guest {
                cancel,
                progress,
                mut reply,
            } => {
                let stop = cancel.child_token();
                let on_progress = |message: &str| drop(progress.send(message.to_owned()));
                let mut guest = Box::pin(self.guest(&stop, &on_progress));
                let guest = tokio::select! {
                    biased;
                    () = reply.closed() => {
                        stop.cancel();
                        guest.await
                    }
                    guest = &mut guest => guest,
                };
                drop(reply.send(guest));
            }
            Request::AllowHostsOnce(hosts) => {
                for host in hosts {
                    if !self.once_hosts.contains(&host) {
                        self.once_hosts.push(host);
                    }
                }
            }
            Request::HostsAllowedOnce(reply) => drop(reply.send(self.once_hosts.clone())),
            Request::RemoveUnusedGuests => {
                let unused = self.guests.remove_unused();
                self.destroy(unused).await;
            }
            Request::RemoveLostGuest(commands, reply) => {
                let lost = self.guests.remove(&commands);
                self.destroy(lost).await;
                let _ = reply.send(());
            }
            Request::Stop(reply) => {
                let all = self.guests.remove_all();
                self.destroy(all).await;
                self.once_hosts.clear();
                let _ = reply.send(());
            }
        }
    }

    async fn guest(
        &mut self,
        cancel: &CancellationToken,
        on_progress: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Guest, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        let (settings, base, full) = self.access.build_configs(&self.once_hosts).await;

        if let Some(current) = self.guests.current.as_ref()
            && current.base == base
            && current.full == full
        {
            let looked = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
                looked = current.look_at_files_anew() => looked,
            };
            if let Err(message) = looked {
                self.record_error("look_at_files", &current.full.image, &message);
            }
            return Ok(current.for_a_command(None));
        }
        let base_changed = self
            .guests
            .current
            .as_ref()
            .is_some_and(|current| current.base != base);
        let config = if base_changed {
            self.once_hosts.clear();
            base.clone()
        } else {
            full.clone()
        };
        let replaced = self.guests.replace_current(&base);
        Box::pin(self.destroy(replaced)).await;
        let (sandbox, instance_lock) = match Box::pin(start_guest(
            &self.cache_dir,
            &sandbox_name(&self.session_id, self.guests.number_of_the_next()),
            &config,
            &settings,
            cancel,
            on_progress,
        ))
        .await
        {
            Ok(started) => started,
            Err(SandboxError::Interrupted) => return Err(SandboxError::Interrupted),
            Err(error) => {
                self.record_error("start", &config.image, &error.to_string());
                return Err(error);
            }
        };
        self.range.send_replace(Some(self.access.range(&config)));
        Ok(self.guests.start_with(RunningGuest {
            sandbox,
            base,
            full: config,
            commands: Arc::default(),
            _lock: instance_lock,
        }))
    }

    fn record_error(&self, event: &'static str, image: &str, message: &str) {
        ErrorRecord::new("sandbox", event, message)
            .in_session(&self.session_id)
            .with_detail("image", image)
            .send();
    }

    async fn destroy(&self, guests: Vec<RunningGuest>) {
        for guest in guests {
            Box::pin(guest.destroy()).await;
        }
    }
}
