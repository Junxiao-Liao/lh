#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::diff::{LineKind, is_unified_diff, parse, render};
use lh_cli::theme::builtin;

const SAMPLE: &str = "--- a/file.rs\n+++ b/file.rs\n@@ -1,3 +1,3 @@\n context line\n-old line\n+new line\n another context\n";

#[test]
fn a_unified_diff_is_detected_and_parsed() {
    assert!(is_unified_diff(SAMPLE));
    assert!(!is_unified_diff("just some text\nno diff here"));
    let diff = parse(SAMPLE);
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "b/file.rs");
    assert_eq!(diff.files[0].hunks.len(), 1);
    let lines = &diff.files[0].hunks[0].lines;
    assert_eq!(lines[0].kind, LineKind::Context);
    assert_eq!(lines[1].kind, LineKind::Remove);
    assert_eq!(lines[1].text, "old line");
    assert_eq!(lines[2].kind, LineKind::Add);
    assert_eq!(lines[2].text, "new line");
}

#[test]
fn rendering_marks_adds_and_removes_with_gutters() {
    let diff = parse(SAMPLE);
    let theme = builtin("dark").unwrap();
    let lines = render(&diff, 80, &theme);
    let text: Vec<String> = lines
        .iter()
        .map(|line| line.spans.iter().map(|span| span.content.as_ref()).collect::<String>())
        .collect();
    assert!(text.iter().any(|line| line.starts_with("- old line")), "{text:?}");
    assert!(text.iter().any(|line| line.starts_with("+ new line")), "{text:?}");
}

#[test]
fn an_empty_diff_renders_nothing() {
    let diff = parse("");
    assert!(diff.files.is_empty());
    let theme = builtin("dark").unwrap();
    assert!(render(&diff, 80, &theme).is_empty());
}