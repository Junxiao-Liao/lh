use std::sync::{Arc, atomic::Ordering};

use lh_core::api::tools::QuestionError;

use super::session::AcpSession;
use crate::acp::{elicitation::OwnedQuestionRequest, permissions::OwnedPermissionRequest, strings};

impl AcpSession {
    pub(crate) fn track_permission(&self, request: &OwnedPermissionRequest) -> u64 {
        let id = self.next_interaction_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.pending_permissions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, Arc::clone(&request.responder));
        id
    }

    pub(crate) fn release_permission(&self, id: u64) {
        self.pending_permissions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id);
    }

    pub(crate) fn track_question(&self, request: &OwnedQuestionRequest) -> u64 {
        let id = self.next_interaction_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.pending_questions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, Arc::clone(&request.responder));
        id
    }

    pub(crate) fn release_question(&self, id: u64) {
        self.pending_questions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id);
    }

    pub(crate) fn cancel_pending_interactions(&self) {
        let permissions = std::mem::take(
            &mut *self
                .pending_permissions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for (_, slot) in permissions {
            let responder = slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(tx) = responder {
                let _ = tx.send(Err(lh_core::api::tools::AnswerError::new(
                    rust_i18n::t!(strings::ERROR_CANCELLED).as_ref(),
                )));
            }
        }
        let questions = std::mem::take(
            &mut *self
                .pending_questions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for (_, slot) in questions {
            let responder = slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(tx) = responder {
                let _ = tx.send(Err(QuestionError::new(
                    rust_i18n::t!(strings::ERROR_CANCELLED).as_ref(),
                )));
            }
        }
    }
}
