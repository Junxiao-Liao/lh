//! The side-question overlay state: a bounded, scrollable answer that never
//! touches the transcript. The cancel flag is shared with the running side
//! request, so closing the overlay stops the call and keeps its spent usage.

use std::sync::{Arc, atomic::AtomicBool};

pub struct BtwOverlay {
    pub question: String,
    pub answer: String,
    pub pending: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    pub scroll: usize,
    pub cancel: Arc<AtomicBool>,
}

impl BtwOverlay {
    pub fn new(question: &str, cancel: Arc<AtomicBool>) -> Self {
        Self {
            question: question.to_owned(),
            answer: String::new(),
            pending: true,
            cancelled: false,
            error: None,
            scroll: 0,
            cancel,
        }
    }

    pub fn delta(&mut self, text: &str) {
        if self.pending {
            self.answer.push_str(text);
        }
    }

    pub fn finish(&mut self, answer: Option<String>, error: Option<String>) {
        self.pending = false;
        if let Some(answer) = answer {
            self.answer = answer;
        }
        self.error = error;
    }

    pub fn close(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        self.cancelled = true;
        self.pending = false;
    }

    pub fn scroll_up(&mut self) {
        self.scroll = self.scroll.saturating_sub(1);
    }

    pub fn scroll_down(&mut self) {
        self.scroll += 1;
    }
}