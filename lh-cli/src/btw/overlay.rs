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

const LONGEST_QUESTION_ABOVE_ITS_ANSWER: usize = 600;

fn first_position(question: &str) -> TextScroll {
    if question.len() > LONGEST_QUESTION_ABOVE_ITS_ANSWER || question.lines().count() > 8 {
        TextScroll::at_end()
    } else {
        TextScroll::default()
    }
}

impl BtwOverlay {
    pub fn new(question: &str, cancel: CancellationToken) -> Self {
        Self {
            question: question.to_owned(),
            answer: String::new(),
            pending: true,
            error: None,
            scroll: first_position(question),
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
