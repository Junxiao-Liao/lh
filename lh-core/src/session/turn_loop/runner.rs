use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    provider::Provider,
    request_construction::build,
    session::{
        Session, SessionOwnership, ensure_title,
        entry_tree::{EntryTree, MessageEntry, text_payload},
        input_admission::{ClaimedInput, DurableInput, InputAdmission},
    },
    store::{
        EntryKind, EntryOrdinal, EntryTreeError, ModelResponse, SessionDatabase, Termination,
        TimestampMs,
    },
    tools::{
        Answerer, ApprovalGate, OutputRecorder, ProjectGrantStore, Reviewer, Tool, ToolCallContext,
        ToolRegistry, tool_call_payload, tool_result_payload,
    },
};

use super::{
    completed_turn::CompletedTurn,
    context::{ContextReason, LiveContexts},
    error::TurnLoopError,
    interrupt::Interrupt,
    recovery::reconcile_lost_results,
    submit::{SubmitHandle, admit_input},
};

/// The capabilities the composition root hands the session runner. A new
/// capability is a new field here, not a new constructor parameter through
/// the call chain.
pub struct SessionDeps {
    pub workspace_root: PathBuf,
    pub session: SessionDatabase,
    pub ownership: Arc<SessionOwnership>,
    pub provider: Box<dyn Provider>,
    pub project_grants: ProjectGrantStore,
}

pub struct SessionRunner {
    session: Session,
    entry_tree: EntryTree,
    input_admission: InputAdmission,
    live_contexts: LiveContexts,
    output_recorder: OutputRecorder,
    ownership: Arc<SessionOwnership>,
    provider: Box<dyn Provider>,
    tools: ToolRegistry,
    approval: ApprovalGate,
    interrupt_state: Arc<AtomicBool>,
}

impl SessionRunner {
    pub(crate) fn new(deps: SessionDeps) -> Self {
        let SessionDeps {
            workspace_root,
            session: database,
            ownership,
            provider,
            project_grants,
        } = deps;
        Self {
            session: Session::new(&database),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            approval: ApprovalGate::new(&workspace_root, &database, project_grants),
            ownership,
            provider,
            tools: ToolRegistry::new(),
            interrupt_state: Arc::new(AtomicBool::new(false)),
        }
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

    pub async fn submit(
        &mut self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&mut self.input_admission, text, now).await
    }

    pub fn submit_handle(&self) -> SubmitHandle {
        SubmitHandle::open(self.input_admission.clone(), Arc::clone(&self.ownership))
    }

    pub async fn run_turns(
        &mut self,
        now: &mut dyn FnMut() -> TimestampMs,
    ) -> Result<Vec<CompletedTurn>, TurnLoopError> {
        self.interrupt_state.store(false, Ordering::Relaxed);
        reconcile_lost_results(&mut self.entry_tree, now).await?;
        let mut completed = Vec::new();
        loop {
            let claimed = self
                .input_admission
                .claim_pending_inputs(now())
                .await
                .map_err(TurnLoopError::InputAdmission)?;
            if claimed.is_empty() {
                return Ok(completed);
            }
            match self.run_turn(claimed, now).await? {
                Some(turn) => {
                    completed.push(turn);
                    if self.interrupt_state.load(Ordering::Relaxed) {
                        return Err(TurnLoopError::Interrupted);
                    }
                }
                None => return Err(TurnLoopError::Interrupted),
            }
        }
    }

    async fn run_turn(
        &mut self,
        claimed: Vec<ClaimedInput>,
        now: &mut dyn FnMut() -> TimestampMs,
    ) -> Result<Option<CompletedTurn>, TurnLoopError> {
        let mut user_entries: Vec<MessageEntry> =
            claimed.iter().map(|input| input.entry.clone()).collect();
        let mut leaf = claimed[claimed.len() - 1].entry.ordinal;
        let start = self.context_start(leaf, now()).await?;
        let first_user_text = if self
            .session
            .metadata()
            .await
            .map_err(TurnLoopError::Session)?
            .title
            .is_none()
        {
            self.entry_tree
                .first_user_text()
                .await
                .map_err(TurnLoopError::EntryTree)?
        } else {
            None
        };
        ensure_title(&mut self.session, first_user_text.as_deref(), now())
            .await
            .map_err(TurnLoopError::Session)?;
        loop {
            if self.interrupt_state.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let request = build(&self.entry_tree, leaf, start)
                .await
                .map_err(TurnLoopError::RequestConstruction)?;
            let ModelResponse { text, tool_calls } = self
                .provider
                .complete(&request)
                .await
                .map_err(TurnLoopError::Provider)?;
            if tool_calls.is_empty() {
                let text = text.unwrap_or_default();
                let assistant_entry = self
                    .entry_tree
                    .append(
                        EntryKind::AssistantMessage,
                        &text_payload(&text).map_err(TurnLoopError::EntryTree)?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                let boundary_entry = self
                    .entry_tree
                    .append(EntryKind::TurnBoundary, "{}", now())
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                return Ok(Some(CompletedTurn {
                    user_entries,
                    assistant_entry,
                    boundary_entry,
                }));
            }
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                leaf = self
                    .entry_tree
                    .append(
                        EntryKind::AssistantMessage,
                        &text_payload(&text).map_err(TurnLoopError::EntryTree)?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?
                    .ordinal;
            }
            let mut interrupted = false;
            for call in tool_calls {
                if self.interrupt_state.load(Ordering::Relaxed) {
                    interrupted = true;
                    break;
                }
                let entry = self
                    .entry_tree
                    .append(
                        EntryKind::ToolCall,
                        &tool_call_payload(&call)
                            .map_err(|source| TurnLoopError::PayloadEncode { source })?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                let result = {
                    let mut context = ToolCallContext {
                        call_entry: entry.ordinal,
                        now: now(),
                        interrupt: Arc::clone(&self.interrupt_state),
                        approval: self.approval.approver(),
                        output: &mut self.output_recorder,
                    };
                    self.tools.execute(&call, &mut context).await
                };
                let result_entry = self
                    .entry_tree
                    .append(
                        EntryKind::ToolResult,
                        &tool_result_payload(&result)
                            .map_err(|source| TurnLoopError::PayloadEncode { source })?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                leaf = result_entry.ordinal;
                if matches!(result.termination, Some(Termination::Interrupted)) {
                    interrupted = true;
                    break;
                }
            }
            if interrupted {
                return Ok(None);
            }
            let claimed_at_step = self
                .input_admission
                .claim_pending_inputs(now())
                .await
                .map_err(TurnLoopError::InputAdmission)?;
            for input in claimed_at_step {
                leaf = input.entry.ordinal;
                user_entries.push(input.entry);
            }
        }
    }

    async fn context_start(
        &mut self,
        leaf: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<EntryOrdinal, TurnLoopError> {
        if let Some(open) = self
            .live_contexts
            .open_live_context()
            .await
            .map_err(TurnLoopError::LiveContext)?
        {
            return Ok(open.start_entry);
        }
        let root = chain_root(&self.entry_tree, leaf).await?;
        self.live_contexts
            .start(root, ContextReason::Creation, now)
            .await
            .map_err(TurnLoopError::LiveContext)?;
        Ok(root)
    }
}

async fn chain_root(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
) -> Result<EntryOrdinal, TurnLoopError> {
    let mut current = leaf;
    loop {
        let entry = entry_tree
            .entry(current)
            .await
            .map_err(TurnLoopError::EntryTree)?
            .ok_or(TurnLoopError::EntryTree(
                EntryTreeError::InvalidTranscript { ordinal: current },
            ))?;
        match entry.parent {
            Some(parent) => current = parent,
            None => return Ok(current),
        }
    }
}
