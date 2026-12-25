use tokio_util::sync::CancellationToken;

use crate::ui::TextScroll;

pub struct BtwOverlay {
    pub question: String,
    pub answer: String,
    pub pending: bool,
    pub error: Option<String>,
    pub scroll: TextScroll,
    pub cancel: CancellationToken,
}

impl BtwOverlay {
    pub fn new(question: &str, cancel: CancellationToken) -> Self {
        Self {
            question: question.to_owned(),
            answer: String::new(),
            pending: true,
            error: None,
            scroll: TextScroll::default(),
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
        self.cancel.cancel();
        self.pending = false;
    }
}
