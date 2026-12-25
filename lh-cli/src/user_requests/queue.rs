use std::collections::VecDeque;

use lh_core::api::tools::QuestionAnswer;
use tokio::sync::oneshot;

use crate::{approval::ApprovalView, composer::Editor, question::QuestionView};

const UNANSWERABLE_MS: u64 = 700;

pub enum UserRequest {
    Approval(Box<ApprovalView>),
    Question {
        view: Box<QuestionView>,
        reply: oneshot::Sender<QuestionAnswer>,
    },
}

impl UserRequest {
    pub fn is_withdrawn(&self) -> bool {
        match self {
            Self::Approval(view) => view.is_withdrawn(),
            Self::Question { reply, .. } => reply.is_closed(),
        }
    }

    pub fn is_editing_text(&self) -> bool {
        matches!(self, Self::Question { view, .. } if view.is_editing_text())
    }

    pub fn has_begun_text(&self) -> bool {
        matches!(self, Self::Question { view, .. } if view.has_begun_text())
    }

    pub fn decline(self) {
        match self {
            Self::Approval(view) => view.deny(),
            Self::Question { reply, .. } => {
                let _ = reply.send(QuestionAnswer::Cancelled);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestFocus {
    Elsewhere,
    JustOpened,
    Ready,
}

#[derive(Default)]
pub struct UserRequests {
    queue: VecDeque<UserRequest>,
    waiting_since_ms: u64,
    answerable_at_ms: u64,
    pub draft_left: bool,
}

impl UserRequests {
    pub fn current(&self) -> Option<&UserRequest> {
        self.queue.front()
    }

    pub fn current_mut(&mut self) -> Option<&mut UserRequest> {
        self.queue.front_mut()
    }

    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn turn_to_request(&mut self, now_ms: u64) {
        self.draft_left = true;
        if self.current().is_some_and(UserRequest::is_editing_text) {
            self.answerable_at_ms = now_ms;
        }
    }

    pub fn push(&mut self, request: UserRequest, now_ms: u64) {
        if self.queue.is_empty() {
            self.waiting_since_ms = now_ms;
            self.restart_grace(now_ms);
        }
        self.queue.push_back(request);
    }

    pub fn restart_grace(&mut self, now_ms: u64) {
        self.answerable_at_ms = now_ms.saturating_add(UNANSWERABLE_MS);
    }

    pub fn is_answerable(&self, now_ms: u64) -> bool {
        now_ms >= self.answerable_at_ms
    }

    pub fn grace_deadline_ms(&self, now_ms: u64) -> Option<u64> {
        (!self.queue.is_empty() && !self.is_answerable(now_ms)).then_some(self.answerable_at_ms)
    }

    pub fn take_current(&mut self, now_ms: u64) -> Option<(UserRequest, u64)> {
        let request = self.queue.pop_front()?;
        Some((request, self.settle(now_ms)))
    }

    pub fn drop_withdrawn(&mut self, now_ms: u64) -> u64 {
        let current_withdrawn = self.current().is_some_and(UserRequest::is_withdrawn);
        self.queue.retain(|request| !request.is_withdrawn());
        if current_withdrawn {
            self.settle(now_ms)
        } else {
            0
        }
    }

    fn settle(&mut self, now_ms: u64) -> u64 {
        self.restart_grace(now_ms);
        if !self.queue.is_empty() {
            return 0;
        }
        self.draft_left = false;
        now_ms.saturating_sub(self.waiting_since_ms)
    }

    pub fn set_scroll(&mut self, offset: usize) {
        match self.current_mut() {
            Some(UserRequest::Approval(view)) => view.scroll = offset,
            Some(UserRequest::Question { view, .. }) => view.set_scroll(offset),
            None => {}
        }
    }

    pub fn clamp_scroll(&mut self, effective_offset: usize, max_offset: usize) {
        match self.current_mut() {
            Some(UserRequest::Approval(view)) => view.scroll = view.scroll.min(max_offset),
            Some(UserRequest::Question { view, .. }) => {
                view.clamp_scroll(effective_offset, max_offset);
            }
            None => {}
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match self.current_mut() {
            Some(UserRequest::Question { view, .. }) => view.active_editor_mut(),
            _ => None,
        }
    }
}
