//! Unified diff parsing. The transcript opens a diff view when a tool result's
//! output is a unified diff; parsing is pure and tolerates partial input.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub files: Vec<FileDiff>,
}

/// Whether the text looks like a unified diff worth opening in the diff view.
pub fn is_unified_diff(text: &str) -> bool {
    let mut has_header = false;
    let mut has_hunk = false;
    for line in text.lines() {
        if line.starts_with("--- ") || line.starts_with("+++ ") {
            has_header = true;
        }
        if line.starts_with("@@") {
            has_hunk = true;
        }
    }
    has_header && has_hunk
}

pub fn parse(text: &str) -> Diff {
    let mut diff = Diff::default();
    let mut current_file: Option<FileDiff> = None;
    let mut current_hunk: Option<Hunk> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            if let Some(file) = current_file.take() {
                diff.files.push(file);
            }
            current_hunk = None;
            current_file = Some(FileDiff {
                path: path.trim().to_owned(),
                hunks: Vec::new(),
            });
        } else if line.starts_with("--- ") {
            continue;
        } else if line.starts_with("@@") {
            if let Some(hunk) = current_hunk.take()
                && let Some(file) = current_file.as_mut() {
                    file.hunks.push(hunk);
                }
            current_hunk = Some(Hunk {
                header: line.to_owned(),
                lines: Vec::new(),
            });
        } else if let Some(hunk) = current_hunk.as_mut() {
            let (kind, text) = if let Some(rest) = line.strip_prefix('+') {
                (LineKind::Add, rest)
            } else if let Some(rest) = line.strip_prefix('-') {
                (LineKind::Remove, rest)
            } else if let Some(rest) = line.strip_prefix(' ') {
                (LineKind::Context, rest)
            } else {
                (LineKind::Context, line)
            };
            hunk.lines.push(DiffLine {
                kind,
                text: text.to_owned(),
            });
        }
    }
    if let Some(hunk) = current_hunk.take()
        && let Some(file) = current_file.as_mut() {
            file.hunks.push(hunk);
        }
    if let Some(file) = current_file.take() {
        diff.files.push(file);
    }
    diff
}