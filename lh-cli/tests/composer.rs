#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::composer::Editor;

#[test]
fn typing_and_cursor_movement() {
    let mut editor = Editor::new();
    editor.insert("hello");
    assert_eq!(editor.text(), "hello");
    editor.move_home();
    editor.move_right();
    editor.insert_char('X');
    assert_eq!(editor.text(), "hXello");
}

#[test]
fn multiline_insert_and_newline() {
    let mut editor = Editor::new();
    editor.insert("one\ntwo");
    assert_eq!(editor.lines().len(), 2);
    assert_eq!(editor.text(), "one\ntwo");
    editor.move_home();
    editor.newline();
    assert_eq!(editor.lines().len(), 3);
}

#[test]
fn backspace_joins_lines() {
    let mut editor = Editor::new();
    editor.insert("one\ntwo");
    editor.move_home();
    editor.backspace();
    assert_eq!(editor.text(), "onetwo");
}

#[test]
fn delete_word_backward_removes_the_last_word() {
    let mut editor = Editor::new();
    editor.insert("hello world");
    editor.delete_word_backward();
    assert_eq!(editor.text(), "hello ");
}

#[test]
fn undo_and_redo_restore_text() {
    let mut editor = Editor::new();
    editor.insert("hello");
    editor.insert(" world");
    editor.undo();
    assert_eq!(editor.text(), "hello");
    editor.redo();
    assert_eq!(editor.text(), "hello world");
}

#[test]
fn history_navigation_preserves_the_draft() {
    let mut editor = Editor::new();
    editor.insert("first");
    editor.submit();
    editor.insert("second");
    editor.submit();
    editor.insert("draft");
    editor.history_previous();
    assert_eq!(editor.text(), "second");
    editor.history_previous();
    assert_eq!(editor.text(), "first");
    editor.history_next();
    assert_eq!(editor.text(), "second");
    editor.history_next();
    assert_eq!(editor.text(), "draft");
}

#[test]
fn submit_clears_and_records_history() {
    let mut editor = Editor::new();
    editor.insert("a prompt");
    let submitted = editor.submit();
    assert_eq!(submitted, "a prompt");
    assert!(editor.is_empty());
    editor.history_previous();
    assert_eq!(editor.text(), "a prompt");
}