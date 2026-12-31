use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use agent_client_protocol::{Error, Result};
use lh_core::api::{
    session::{
        MessageEntry, NativeDelegation, PlanEntry, SessionRunner, TurnLoopError, UserMessage,
    },
    tools::{ApprovalMode, ModelReviewer},
};
use lh_core::bootstrap;
use tokio::sync::Notify;

use super::{internal_error_with_detail, workspace::WorkspaceContext};
use crate::{
    acp::{
        commands::{SlashDisposition, answer_during_turn, try_execute_slash},
        domain::UsageSnapshot,
        elicitation::QuestionReplySender,
        permissions::AnswerReplySender,
        strings,
    },
    engine::now_ms,
};

pub(crate) struct AcpSession {
    pub id: String,
    pub workspace: Arc<WorkspaceContext>,
    pub cwd: PathBuf,
    pub runner: Arc<SessionRunner>,
    pub reviewer: Arc<ModelReviewer>,
    pub reviewer_follows_main: bool,
    pub native_delegation: NativeDelegation,
    pub closed: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
    pub turn_state: StdMutex<TurnQueueState>,
    pub turn_notify: Notify,
    pub(super) next_interaction_id: AtomicU64,
    pub(super) pending_permissions: StdMutex<HashMap<u64, AnswerReplySender>>,
    pub(super) pending_questions: StdMutex<HashMap<u64, QuestionReplySender>>,
    pub(super) next_msg_id: AtomicU64,
}

pub(crate) struct TurnQueueState {
    pub active: bool,
    pub foreground_work: bool,
    pub cancelled: bool,
    pub cancel_epoch: u64,
    pub held_prompts: VecDeque<u64>,
    pub next_ticket: u64,
}

pub(crate) enum PromptSlot {
    Immediate,
    Held { ticket: u64, cancel_epoch: u64 },
}

pub(crate) enum PromptRunOutcome {
    Completed,
    Cancelled,
    CommandOutput { text: String },
}

pub(crate) enum SteerOutcome {
    Idle,
    Steered,
    Answered { text: String },
}

impl AcpSession {
    pub(crate) async fn skill_catalog(&self) -> lh_core::api::skills::SkillCatalog {
        let root = self.workspace.root.clone();
        let cwd = self.cwd.clone();
        let home = self.workspace.home.clone();
        tokio::task::spawn_blocking(move || {
            bootstrap::discover_skills(&root, Some(&cwd), Some(&home))
        })
        .await
        .unwrap_or_default()
    }

    pub(crate) fn request_cancel(&self) {
        {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.cancelled.store(true, Ordering::Relaxed);
            self.runner.interrupt().request();
            state.cancelled = true;
            state.cancel_epoch += 1;
        }
        self.cancel_pending_interactions();
        self.turn_notify.notify_waiters();
    }

    pub(crate) async fn fail_closed_shutdown(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.request_cancel();
        {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.active = false;
        }
        self.turn_notify.notify_waiters();
        self.runner.terminate_background(now_ms()).await;
        Box::pin(self.runner.end_session()).await;
    }

    pub(crate) fn admit_prompt_slot(&self) -> PromptSlot {
        let mut state = self
            .turn_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.foreground_work || !state.held_prompts.is_empty() {
            let ticket = state.next_ticket;
            state.next_ticket += 1;
            state.held_prompts.push_back(ticket);
            PromptSlot::Held {
                ticket,
                cancel_epoch: state.cancel_epoch,
            }
        } else {
            state.foreground_work = true;
            state.cancelled = false;
            self.runner.interrupt().reset();
            self.cancelled.store(false, Ordering::Relaxed);
            PromptSlot::Immediate
        }
    }

    pub(crate) async fn wait_for_turn_slot(&self, ticket: u64, cancel_epoch: u64) -> Result<()> {
        loop {
            let notified = self.turn_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = self
                    .turn_state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if !state.active || state.cancel_epoch != cancel_epoch {
                    state.held_prompts.retain(|held| *held != ticket);
                    drop(state);
                    self.turn_notify.notify_waiters();
                    return Err(Error::request_cancelled());
                }
                if !state.foreground_work && state.held_prompts.front() == Some(&ticket) {
                    state.held_prompts.pop_front();
                    state.foreground_work = true;
                    state.cancelled = false;
                    self.runner.interrupt().reset();
                    self.cancelled.store(false, Ordering::Relaxed);
                    return Ok(());
                }
            }
            notified.await;
        }
    }

    pub(crate) fn foreground_active(&self) -> bool {
        let state = self
            .turn_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.active && state.foreground_work
    }

    pub(crate) async fn steer_prompt_text(&self, prompt: &str) -> Result<SteerOutcome> {
        if prompt.trim().is_empty() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_PROMPT_EMPTY).to_string()));
        }
        if !self.foreground_active() {
            return Ok(SteerOutcome::Idle);
        }
        if let Some(
            SlashDisposition::Handled { output: text } | SlashDisposition::Failed { message: text },
        ) = Box::pin(answer_during_turn(prompt, self, now_ms())).await
        {
            return Ok(SteerOutcome::Answered { text });
        }
        self.runner
            .submit_if_active(self.runner.message_typed_by_user(prompt), now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
            .map(|input| match input {
                Some(_) => SteerOutcome::Steered,
                None => SteerOutcome::Idle,
            })
    }

    pub(crate) fn finish_foreground_work(&self) -> bool {
        let cancelled = {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let was_cancelled = state.cancelled || self.cancelled.load(Ordering::Relaxed);
            state.foreground_work = false;
            state.cancelled = false;
            self.cancelled.store(false, Ordering::Relaxed);
            was_cancelled
        };
        self.turn_notify.notify_waiters();
        cancelled
    }

    pub(crate) fn next_message_id(&self, prefix: &str) -> String {
        let seq = self.next_msg_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{prefix}-{seq}")
    }

    pub(crate) fn current_mode(&self) -> ApprovalMode {
        self.runner.approval_mode()
    }

    pub(crate) async fn active_entries(&self) -> Result<Vec<MessageEntry>> {
        self.runner
            .active_branch_entries()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
    }

    pub(crate) async fn active_plan(&self) -> Result<Vec<PlanEntry>> {
        self.runner
            .plan()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
    }

    pub(crate) async fn usage_snapshot(&self) -> Option<UsageSnapshot> {
        let usage = self.runner.context_usage().await.ok()?;
        usage.window.map(|size| UsageSnapshot {
            used: usage.tokens.unwrap_or_default(),
            size,
        })
    }

    pub(crate) async fn run_prompt_text(&self, prompt: &str) -> Result<PromptRunOutcome> {
        if prompt.trim().is_empty() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_PROMPT_EMPTY).to_string()));
        }
        if prompt.trim_start().starts_with('/') {
            return match Box::pin(try_execute_slash(prompt, self, now_ms())).await {
                SlashDisposition::NotSlash => {
                    let message = self.runner.message_typed_by_user(prompt);
                    Box::pin(self.execute_model_turn(message)).await
                }
                SlashDisposition::Handled { output } => {
                    Ok(PromptRunOutcome::CommandOutput { text: output })
                }
                SlashDisposition::Cancelled => Ok(PromptRunOutcome::Cancelled),
                SlashDisposition::Failed { message } => {
                    Err(Error::new(Error::invalid_params().code, message.clone()).data(message))
                }
                SlashDisposition::ForwardPrompt { text } => {
                    Box::pin(self.execute_model_turn(text.into())).await
                }
            };
        }
        Box::pin(self.execute_model_turn(self.runner.message_typed_by_user(prompt))).await
    }

    async fn execute_model_turn(&self, message: UserMessage) -> Result<PromptRunOutcome> {
        self.runner
            .submit(message, now_ms())
            .await
            .map_err(|error| internal_error_with_detail(error.to_string()))?;
        match Box::pin(self.runner.run_turns(&mut now_ms)).await {
            Ok(_) => Ok(PromptRunOutcome::Completed),
            Err(TurnLoopError::Interrupted) => Ok(PromptRunOutcome::Cancelled),
            Err(error) => Err(internal_error_with_detail(error.to_string())),
        }
    }
}
