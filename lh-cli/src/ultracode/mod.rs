mod keyword;
mod strings;

pub use keyword::{
    dismiss_at_cursor, dismiss_word, forget_dismissal_without_word, highlighted_words,
    starts_ultracode, word_at_cursor_hint,
};
