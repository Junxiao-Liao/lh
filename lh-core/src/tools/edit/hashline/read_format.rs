use std::fmt::Write as _;

use crate::tools::files::{LineCoverage, ServedLines, lines};

const CONTEXT_LINE_BYTES: usize = 512;
const CONTEXT_RADIUS: u64 = 3;
const CONTEXT_LINES: usize = 40;
const CUT_MARK: &str = "…";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShownLines {
    pub text: String,
    pub whole: LineCoverage,
}

pub(crate) fn format_body(path: &str, tag: &str, served: &ServedLines) -> ShownLines {
    let mut text = format!("[{path}#{tag}]\n");
    for (number, line) in (served.first_line..).zip(lines(&served.text)) {
        let mark = if served.ends_inside_a_line() {
            CUT_MARK
        } else {
            ""
        };
        let _ = writeln!(text, "{number}:{line}{mark}");
    }
    let mut whole = LineCoverage::default();
    if !served.ends_inside_a_line() {
        whole.add(served.first_line, served.last_line);
    }
    ShownLines { text, whole }
}

pub(super) fn format_context(lines: &[&str], anchors: &[u64]) -> ShownLines {
    let mut wanted = LineCoverage::default();
    for anchor in anchors {
        wanted.add(
            anchor.saturating_sub(CONTEXT_RADIUS).max(1),
            anchor
                .saturating_add(CONTEXT_RADIUS)
                .min(lines.len() as u64),
        );
    }
    let mut rows = (1..)
        .zip(lines)
        .filter(|(number, _)| wanted.contains(*number));
    let mut text = String::new();
    let mut whole = LineCoverage::default();
    for (number, line) in rows.by_ref().take(CONTEXT_LINES) {
        if line.len() <= CONTEXT_LINE_BYTES {
            whole.add(number, number);
            let _ = writeln!(text, "{number}:{line}");
        } else {
            let start = line
                .get(..line.floor_char_boundary(CONTEXT_LINE_BYTES))
                .unwrap_or_default();
            let _ = writeln!(text, "{number}:{start}{CUT_MARK}");
        }
    }
    if rows.next().is_some() {
        let _ = writeln!(text, "{CUT_MARK}");
    }
    ShownLines { text, whole }
}
