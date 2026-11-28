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
    let mut pending_old_path: Option<String> = None;
    for line in text.lines() {
        if let Some(old_path) = line.strip_prefix("--- ") {
            pending_old_path = Some(clean_diff_path(old_path));
        } else if let Some(new_path) = line.strip_prefix("+++ ") {
            if let Some(hunk) = current_hunk.take()
                && let Some(file) = current_file.as_mut()
            {
                file.hunks.push(hunk);
            }
            if let Some(file) = current_file.take() {
                diff.files.push(file);
            }
            let cleaned_new = clean_diff_path(new_path);
            let display_path = if cleaned_new == "/dev/null" {
                match pending_old_path.take() {
                    Some(old) if old != "/dev/null" => format!("{old} (deleted)"),
                    _ => cleaned_new,
                }
            } else {
                pending_old_path = None;
                cleaned_new
            };
            current_file = Some(FileDiff {
                path: display_path,
                hunks: Vec::new(),
            });
        } else if line.starts_with("@@") {
            if let Some(hunk) = current_hunk.take()
                && let Some(file) = current_file.as_mut()
            {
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
        && let Some(file) = current_file.as_mut()
    {
        file.hunks.push(hunk);
    }
    if let Some(file) = current_file.take() {
        diff.files.push(file);
    }
    diff
}

fn clean_diff_path(raw: &str) -> String {
    let trimmed = raw.trim().split('\t').next().unwrap_or("").trim();
    trimmed
        .strip_prefix("a/")
        .or_else(|| trimmed.strip_prefix("b/"))
        .unwrap_or(trimmed)
        .to_owned()
}
