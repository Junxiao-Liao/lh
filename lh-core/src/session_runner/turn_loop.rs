use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    project_state::sessions_directory,
    provider::{ModelResponse, Provider},
    session_store::{
        ClaimedInput, ContextReason, DurableInput, EntryKind, EntryOrdinal, MessageEntry,
        SessionId, SessionStore, TimestampMs,
    },
    tools::{
        Answerer, ApprovalGate, Reviewer, Termination, Tool, ToolCallContext, ToolRegistry,
        tool_call_payload, tool_result_payload,
    },
    writer_lock::{LockError, OwnerGuard, WriterLock},
};

use super::{
    completed_turn::CompletedTurn,
    error::RunnerError,
    interrupt::Interrupt,
    lost_result::reconcile_lost_results,
    model_request::model_request,
    submit::{SubmitHandle, admit_input},
    text_payload::text_payload,
    title,
};

pub struct SessionRunner {
    sessions_directory: PathBuf,
    id: SessionId,
    store: SessionStore,
    ownership: Arc<OwnerGuard>,
    provider: Box<dyn Provider>,
    tools: ToolRegistry,
    approval: ApprovalGate,
    interrupt_state: Arc<AtomicBool>,
}

impl SessionRunner {
    pub fn open(
        workspace_root: &Path,
        id: &SessionId,
        provider: Box<dyn Provider>,
        now: TimestampMs,
    ) -> Result<Self, RunnerError> {
        let sessions_directory = sessions_directory(workspace_root);
        let lock = WriterLock::for_session(&sessions_directory, id);
        let ownership = Arc::new(map_lock(lock.try_acquire())?);
        let store = SessionStore::open(&sessions_directory, id, now)?;
        Ok(Self {
            sessions_directory,
            id: id.clone(),
            store,
            ownership,
            provider,
            tools: ToolRegistry::new(),
            approval: ApprovalGate::new(workspace_root),
            interrupt_state: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn register_tool(&mut self, tool: Box<dyn Tool>) {
        self.tools.register(tool);
    }

    pub fn set_reviewer(&mut self, reviewer: Box<dyn Reviewer>) {
        self.approval.set_reviewer(reviewer);
    }

    pub fn set_answerer(&mut self, answerer: Box<dyn Answerer>) {
        self.approval.set_answerer(answerer);
    }

    pub fn interrupt(&self) -> Interrupt {
        Interrupt::from_state(&self.interrupt_state)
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
        self.interrupt_state.store(false, Ordering::Relaxed);
        reconcile_lost_results(&mut self.store, now)?;
        let mut completed = Vec::new();
        loop {
            let claimed = self.store.claim_pending_inputs(now())?;
            if claimed.is_empty() {
                return Ok(completed);
            }
            match self.run_turn(claimed, now)? {
                Some(turn) => {
                    completed.push(turn);
                    if self.interrupt_state.load(Ordering::Relaxed) {
                        return Err(RunnerError::Interrupted);
                    }
                }
                None => return Err(RunnerError::Interrupted),
            }
        }
    }

    fn run_turn(
        &mut self,
        claimed: Vec<ClaimedInput>,
        now: &mut dyn FnMut() -> TimestampMs,
    ) -> Result<Option<CompletedTurn>, RunnerError> {
        let mut user_entries: Vec<MessageEntry> =
            claimed.iter().map(|input| input.entry.clone()).collect();
        let mut leaf = claimed[claimed.len() - 1].entry.ordinal;
        let start = self.context_start(leaf, now())?;
        title::ensure_title(&mut self.store, now())?;
        loop {
            if self.interrupt_state.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let request = model_request(&self.store, leaf, start)?;
            let ModelResponse { text, tool_calls } = self
                .provider
                .complete(&request)
                .map_err(RunnerError::from)?;
            if tool_calls.is_empty() {
                let text = text.unwrap_or_default();
                let assistant_entry = self.store.append_entry(
                    EntryKind::AssistantMessage,
                    &text_payload(&text)?,
                    now(),
                )?;
                let boundary_entry =
                    self.store
                        .append_entry(EntryKind::TurnBoundary, "{}", now())?;
                return Ok(Some(CompletedTurn {
                    user_entries,
                    assistant_entry,
                    boundary_entry,
                }));
            }
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                leaf = self
                    .store
                    .append_entry(EntryKind::AssistantMessage, &text_payload(&text)?, now())?
                    .ordinal;
            }
            let mut interrupted = false;
            for call in tool_calls {
                if self.interrupt_state.load(Ordering::Relaxed) {
                    interrupted = true;
                    break;
                }
                let entry = self.store.append_entry(
                    EntryKind::ToolCall,
                    &tool_call_payload(&call)
                        .map_err(|source| RunnerError::PayloadEncode { source })?,
                    now(),
                )?;
                let result = {
                    let mut context = ToolCallContext {
                        store: &mut self.store,
                        call_entry: entry.ordinal,
                        now: now(),
                        interrupt: &self.interrupt_state,
                        approval: &mut self.approval,
                    };
                    self.tools.execute(&call, &mut context)
                };
                let result_entry = self.store.append_entry(
                    EntryKind::ToolResult,
                    &tool_result_payload(&result)
                        .map_err(|source| RunnerError::PayloadEncode { source })?,
                    now(),
                )?;
                leaf = result_entry.ordinal;
                if matches!(result.termination, Some(Termination::Interrupted)) {
                    interrupted = true;
                    break;
                }
            }
            if interrupted {
                return Ok(None);
            }
            let claimed_at_step = self.store.claim_pending_inputs(now())?;
            for input in claimed_at_step {
                leaf = input.entry.ordinal;
                user_entries.push(input.entry);
            }
        }
    }

    fn context_start(
        &mut self,
        leaf: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<EntryOrdinal, RunnerError> {
        if let Some(open) = self.store.open_live_context()? {
            return Ok(open.start_entry);
        }
        let root = chain_root(&self.store, leaf)?;
        self.store
            .start_live_context(root, ContextReason::Creation, now)?;
        Ok(root)
    }
}

fn chain_root(store: &SessionStore, leaf: EntryOrdinal) -> Result<EntryOrdinal, RunnerError> {
    let mut current = leaf;
    loop {
        let entry = store
            .entry(current)?
            .ok_or(RunnerError::InvalidTranscript { ordinal: current })?;
        match entry.parent {
            Some(parent) => current = parent,
            None => return Ok(current),
        }
    }
}

fn map_lock(result: Result<OwnerGuard, LockError>) -> Result<OwnerGuard, RunnerError> {
    match result {
        Ok(guard) => Ok(guard),
        Err(LockError::Busy { path }) => Err(RunnerError::Busy { lock_file: path }),
        Err(error) => Err(RunnerError::Lock(error)),
    }
}
