use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    provider::{ModelResponse, Provider},
    session_store::{
        ClaimedInput, ContextReason, DurableInput, EntryKind, EntryOrdinal, SessionId,
        SessionStore, TimestampMs,
    },
    writer_lock::{LockError, OwnerGuard, WriterLock},
};

use super::{
    error::RunnerError,
    projection,
    submit::{SubmitHandle, admit_input},
    types::CompletedTurn,
};

pub struct SessionRunner {
    sessions_directory: PathBuf,
    id: SessionId,
    store: SessionStore,
    ownership: Arc<OwnerGuard>,
    provider: Box<dyn Provider>,
}

impl SessionRunner {
    pub fn open(
        sessions_directory: &Path,
        id: &SessionId,
        provider: Box<dyn Provider>,
        now: TimestampMs,
    ) -> Result<Self, RunnerError> {
        let lock = WriterLock::for_session(sessions_directory, id);
        let ownership = Arc::new(map_lock(lock.try_acquire())?);
        let store = SessionStore::open(sessions_directory, id, now)?;
        Ok(Self {
            sessions_directory: sessions_directory.to_path_buf(),
            id: id.clone(),
            store,
            ownership,
            provider,
        })
    }

    pub fn submit(&mut self, text: &str, now: TimestampMs) -> Result<DurableInput, RunnerError> {
        admit_input(&mut self.store, text, now)
    }

    pub fn submit_handle(&self, now: TimestampMs) -> Result<SubmitHandle, RunnerError> {
        SubmitHandle::open(
            &self.sessions_directory,
            &self.id,
            Arc::clone(&self.ownership),
            now,
        )
    }

    pub fn run_turns(
        &mut self,
        now: &mut dyn FnMut() -> TimestampMs,
    ) -> Result<Vec<CompletedTurn>, RunnerError> {
        let mut completed = Vec::new();
        loop {
            let claimed = self.store.claim_pending_inputs(now())?;
            if claimed.is_empty() {
                return Ok(completed);
            }
            completed.push(self.run_turn(claimed, now)?);
        }
    }

    fn run_turn(
        &mut self,
        claimed: Vec<ClaimedInput>,
        now: &mut dyn FnMut() -> TimestampMs,
    ) -> Result<CompletedTurn, RunnerError> {
        let leaf = claimed[claimed.len() - 1].entry.ordinal;
        let start = self.context_start(leaf, now())?;
        self.ensure_title(now())?;
        let request = projection::model_request(&self.store, leaf, start)?;
        let ModelResponse { text } = self
            .provider
            .complete(&request)
            .map_err(RunnerError::from)?;
        let assistant_entry = self.store.append_entry(
            EntryKind::AssistantMessage,
            &projection::text_payload(&text)?,
            now(),
        )?;
        let boundary_entry = self
            .store
            .append_entry(EntryKind::TurnBoundary, "{}", now())?;
        Ok(CompletedTurn {
            user_entries: claimed.into_iter().map(|input| input.entry).collect(),
            assistant_entry,
            boundary_entry,
        })
    }

    fn context_start(
        &mut self,
        leaf: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<EntryOrdinal, RunnerError> {
        if let Some(open) = self.store.open_live_context()? {
            return Ok(open.start_entry);
        }
        let root = projection::chain_root(&self.store, leaf)?;
        self.store
            .start_live_context(root, ContextReason::Creation, now)?;
        Ok(root)
    }

    fn ensure_title(&mut self, now: TimestampMs) -> Result<(), RunnerError> {
        if self.store.metadata()?.title.is_some() {
            return Ok(());
        }
        if let Some(entry) = projection::first_user_entry(&self.store)? {
            let title = projection::derived_title(projection::entry_text(&entry)?);
            self.store.set_title(&title, now)?;
        }
        Ok(())
    }
}

fn map_lock(result: Result<OwnerGuard, LockError>) -> Result<OwnerGuard, RunnerError> {
    match result {
        Ok(guard) => Ok(guard),
        Err(LockError::Busy { path }) => Err(RunnerError::Busy { lock_file: path }),
        Err(error) => Err(RunnerError::Lock(error)),
    }
}
