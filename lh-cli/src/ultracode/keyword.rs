use lh_core::api::dynamic_workflows::ultracode_words;
use rust_i18n::t;

use super::strings::WORD_AT_CURSOR;
use crate::composer::{Editor, WordInLine};

pub fn highlighted_words(editor: &Editor, keyword_is_on: bool) -> Vec<WordInLine> {
    if !keyword_is_on || editor.keyword_is_dismissed() {
        return Vec::new();
    }
    let text = editor.text();
    ultracode_words(&text)
        .into_iter()
        .map(|word| {
            let before = text.get(..word.start).unwrap_or_default();
            let line_start = before.rfind('\n').map_or(0, |line_break| line_break + 1);
            let column = before
                .get(line_start..)
                .map_or(0, |start| start.chars().count());
            WordInLine {
                line: before.matches('\n').count(),
                columns: column..column + word.len(),
            }
        })
        .collect()
}

pub fn starts_ultracode(editor: &Editor, keyword_is_on: bool) -> bool {
    !highlighted_words(editor, keyword_is_on).is_empty()
}

fn cursor_follows_word(editor: &Editor, keyword_is_on: bool) -> bool {
    let cursor = editor.cursor();
    highlighted_words(editor, keyword_is_on)
        .iter()
        .any(|word| (word.line, word.columns.end) == cursor)
}

pub fn word_at_cursor_hint(editor: &Editor, keyword_is_on: bool) -> Option<String> {
    cursor_follows_word(editor, keyword_is_on).then(|| t!(WORD_AT_CURSOR).to_string())
}

pub fn dismiss_at_cursor(editor: &mut Editor, keyword_is_on: bool) -> bool {
    let is_dismissed =
        !editor.whole_text_is_selected() && cursor_follows_word(editor, keyword_is_on);
    if is_dismissed {
        editor.dismiss_keyword();
    }
    is_dismissed
}

pub fn dismiss_word(editor: &mut Editor) {
    editor.dismiss_keyword();
    forget_dismissal_without_word(editor);
}

pub fn forget_dismissal_without_word(editor: &mut Editor) {
    if editor.keyword_is_dismissed() && ultracode_words(&editor.text()).is_empty() {
        editor.forget_dismissed_keyword();
    }
}
