use rust_i18n::t;

use super::{
    exact::fresh_span,
    strings::{EDIT_DIFF_AMBIGUOUS, EDIT_DIFF_CONTEXT, EDIT_DIFF_PARSE, EDIT_NO_CHANGE},
};
use crate::tools::files::lines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatch {
    pub path: String,
    pub create: bool,
    pub delete: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_lines: Vec<String>,
    pub new_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchError {
    Parse { line: usize, detail: String },
    ContextNotFound { index: usize, span: String },
    Ambiguous { index: usize, count: usize },
    NoChange,
}

impl PatchError {
    pub fn message(&self, path: &str) -> String {
        match self {
            Self::Parse { line, detail } => {
                t!(EDIT_DIFF_PARSE, line = line, detail = detail.as_str())
            }
            Self::ContextNotFound { index, span } => t!(
                EDIT_DIFF_CONTEXT,
                index = index + 1,
                path = path,
                span = span.as_str()
            ),
            Self::Ambiguous { index, count } => {
                t!(
                    EDIT_DIFF_AMBIGUOUS,
                    index = index + 1,
                    count = count,
                    path = path
                )
            }
            Self::NoChange => t!(EDIT_NO_CHANGE, path = path),
        }
        .to_string()
    }
}

pub fn parse(diff: &str) -> Result<Vec<FilePatch>, PatchError> {
    let mut files: Vec<FilePatch> = Vec::new();
    let mut current: Option<FilePatch> = None;
    let mut hunk: Option<Hunk> = None;
    for (index, line) in diff.lines().enumerate() {
        let number = index + 1;
        if let Some(old_path) = line.strip_prefix("--- ")
            && diff
                .lines()
                .nth(index + 1)
                .is_some_and(|next| next.starts_with("+++ "))
        {
            flush_hunk(&mut hunk, &mut current, number)?;
            if let Some(file) = current.take() {
                files.push(file);
            }
            let new_line = diff
                .lines()
                .nth(index + 1)
                .ok_or_else(|| parse_error(number, "--- header has no +++ pair"))?;
            let new_path = new_line
                .strip_prefix("+++ ")
                .ok_or_else(|| parse_error(number + 1, "expected a +++ header"))?;
            let old_path = old_path.trim();
            let new_path = new_path.trim();
            current = Some(FilePatch {
                path: strip_prefix(if new_path == "/dev/null" {
                    old_path
                } else {
                    new_path
                }),
                create: old_path == "/dev/null",
                delete: new_path == "/dev/null",
                hunks: Vec::new(),
            });
            continue;
        }
        if hunk.is_none() && line.starts_with("+++ ") {
            continue;
        }
        if let Some(header) = line.strip_prefix("@@") {
            flush_hunk(&mut hunk, &mut current, number)?;
            if current.is_none() {
                return Err(parse_error(number, "hunk outside a file section"));
            }
            hunk = Some(parse_hunk_header(header, number)?);
            continue;
        }
        if line.starts_with("\\ ") {
            continue;
        }
        if let Some(active) = hunk.as_mut() {
            if let Some(rest) = line.strip_prefix(' ') {
                active.old_lines.push(rest.to_owned());
                active.new_lines.push(rest.to_owned());
            } else if let Some(rest) = line.strip_prefix('-') {
                active.old_lines.push(rest.to_owned());
            } else if let Some(rest) = line.strip_prefix('+') {
                active.new_lines.push(rest.to_owned());
            } else if line.is_empty() {
                active.old_lines.push(String::new());
                active.new_lines.push(String::new());
            } else {
                return Err(parse_error(number, "expected a context, - or + diff line"));
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        return Err(parse_error(number, "expected a --- header or a hunk"));
    }
    flush_hunk(&mut hunk, &mut current, diff.lines().count())?;
    files.extend(current);
    if files.is_empty() {
        return Err(parse_error(1, "the diff has no file sections"));
    }
    for file in &files {
        if file.hunks.is_empty() && !file.create && !file.delete {
            return Err(parse_error(1, "a file section has no hunks"));
        }
    }
    Ok(files)
}

/// Applies hunks with a fuzzy seek: exact context first, then trim-end and
/// trim-both passes. The stated line number disambiguates multiple exact
/// matches; any other ambiguity is refused.
pub fn apply(text: &str, hunks: &[Hunk]) -> Result<String, PatchError> {
    let mut current: Vec<String> = lines(text).into_iter().map(str::to_owned).collect();
    let mut offset: isize = 0;
    for (index, hunk) in hunks.iter().enumerate() {
        if hunk.old_lines.is_empty() {
            let position = hunk
                .old_start
                .saturating_add_signed(offset)
                .min(current.len());
            current.splice(position..position, hunk.new_lines.iter().cloned());
            offset += hunk.new_lines.len() as isize;
            continue;
        }
        let hint = hunk
            .old_start
            .saturating_sub(1)
            .saturating_add_signed(offset);
        let found =
            seek(&current, &hunk.old_lines, hint).ok_or_else(|| PatchError::ContextNotFound {
                index,
                span: fresh_span(text),
            })?;
        let (position, count) = found;
        if count > 1 {
            return Err(PatchError::Ambiguous { index, count });
        }
        current.splice(
            position..position + hunk.old_lines.len(),
            hunk.new_lines.iter().cloned(),
        );
        offset += hunk.new_lines.len() as isize - hunk.old_lines.len() as isize;
    }
    let mut result = current.join("\n");
    if !result.is_empty() && (text.ends_with('\n') || text.is_empty()) {
        result.push('\n');
    }
    if result == text {
        return Err(PatchError::NoChange);
    }
    Ok(result)
}

/// Returns the chosen position and the total match count; a unique match wins,
/// and the hint disambiguates several exact matches.
fn seek(lines: &[String], target: &[String], hint: usize) -> Option<(usize, usize)> {
    for pass in [MatchPass::Exact, MatchPass::TrimEnd, MatchPass::TrimBoth] {
        let matches: Vec<usize> = (0..=lines.len().saturating_sub(target.len()))
            .filter(|start| {
                lines[*start..*start + target.len()]
                    .iter()
                    .zip(target)
                    .all(|(line, wanted)| pass.equal(line, wanted))
            })
            .collect();
        match matches.len() {
            0 => continue,
            1 => return Some((matches[0], 1)),
            count => {
                if pass == MatchPass::Exact && matches.contains(&hint) {
                    return Some((hint, 1));
                }
                return Some((matches[0], count));
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatchPass {
    Exact,
    TrimEnd,
    TrimBoth,
}

impl MatchPass {
    fn equal(self, line: &str, wanted: &str) -> bool {
        match self {
            Self::Exact => line == wanted,
            Self::TrimEnd => line.trim_end() == wanted.trim_end(),
            Self::TrimBoth => line.trim() == wanted.trim(),
        }
    }
}

fn flush_hunk(
    hunk: &mut Option<Hunk>,
    current: &mut Option<FilePatch>,
    number: usize,
) -> Result<(), PatchError> {
    if let Some(active) = hunk.take() {
        let file = current
            .as_mut()
            .ok_or_else(|| parse_error(number, "hunk outside a file section"))?;
        file.hunks.push(active);
    }
    Ok(())
}

fn parse_hunk_header(header: &str, number: usize) -> Result<Hunk, PatchError> {
    let header = header
        .split("@@")
        .next()
        .ok_or_else(|| parse_error(number, "malformed hunk header"))?;
    let old = header
        .split_whitespace()
        .find(|part| part.starts_with('-'))
        .ok_or_else(|| parse_error(number, "hunk header has no - range"))?;
    let start = old
        .trim_start_matches('-')
        .split(',')
        .next()
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| parse_error(number, "hunk start is not a line number"))?;
    Ok(Hunk {
        old_start: start,
        old_lines: Vec::new(),
        new_lines: Vec::new(),
    })
}

fn strip_prefix(path: &str) -> String {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_owned()
}

fn parse_error(line: usize, detail: &str) -> PatchError {
    PatchError::Parse {
        line,
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    const DIFF: &str = "--- a/f.txt\n+++ b/f.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n";

    #[test]
    fn a_git_diff_parses_and_applies_with_stripped_prefixes() {
        let files = parse(DIFF).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "f.txt");
        assert!(!files[0].create);
        let result = apply("one\ntwo\nthree\n", &files[0].hunks).unwrap();
        assert_eq!(result, "one\nTWO\nthree\n");
    }

    #[test]
    fn a_wrong_line_number_is_ignored_when_context_is_unique() {
        let files = parse("--- f\n+++ f\n@@ -99,3 +99,3 @@\n one\n-two\n+TWO\n three\n").unwrap();
        let result = apply("one\ntwo\nthree\n", &files[0].hunks).unwrap();
        assert_eq!(result, "one\nTWO\nthree\n");
    }

    #[test]
    fn trim_passes_repair_whitespace_drift() {
        let hunk = Hunk {
            old_start: 0,
            old_lines: vec!["target".into()],
            new_lines: vec!["replaced".into()],
        };
        assert_eq!(
            apply("  target  \n", std::slice::from_ref(&hunk)).unwrap(),
            "replaced\n"
        );
        let hunk2 = Hunk {
            old_start: 0,
            old_lines: vec!["target".into()],
            new_lines: vec!["replaced".into()],
        };
        assert_eq!(apply("\ttarget\n", &[hunk2]).unwrap(), "replaced\n");
    }

    #[test]
    fn ambiguous_context_is_refused_unless_the_hint_matches() {
        let hunk = Hunk {
            old_start: 2,
            old_lines: vec!["dup".into()],
            new_lines: vec!["x".into()],
        };
        assert_eq!(
            apply("dup\ndup\n", std::slice::from_ref(&hunk)).unwrap(),
            "dup\nx\n"
        );
        let unhinted = Hunk {
            old_start: 9,
            ..hunk
        };
        assert!(matches!(
            apply("dup\ndup\n", &[unhinted]),
            Err(PatchError::Ambiguous { count: 2, .. })
        ));
    }

    #[test]
    fn missing_context_reports_a_fresh_span() {
        let hunk = Hunk {
            old_start: 0,
            old_lines: vec!["absent".into()],
            new_lines: vec!["x".into()],
        };
        let failure = apply("present\n", &[hunk]).unwrap_err();
        let PatchError::ContextNotFound { span, .. } = failure else {
            panic!("expected missing context");
        };
        assert!(span.contains("present"));
    }

    #[test]
    fn creation_and_deletion_sections_parse() {
        let files = parse(
            "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\
             --- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n",
        )
        .unwrap();
        assert!(files[0].create);
        assert_eq!(files[0].path, "new.txt");
        assert!(files[1].delete);
        assert_eq!(apply("", &files[0].hunks).unwrap(), "one\ntwo\n");
    }

    #[test]
    fn multi_hunk_edits_apply_in_order() {
        let files = parse("--- f\n+++ f\n@@ -1 +1 @@\n-a\n+A\n@@ -3 +3 @@\n-c\n+C\n").unwrap();
        assert_eq!(apply("a\nb\nc\n", &files[0].hunks).unwrap(), "A\nb\nC\n");
    }

    #[test]
    fn malformed_diffs_fail_by_line() {
        assert!(parse("not a diff").is_err());
        assert!(parse("--- f\n").is_err());
        assert!(parse("--- f\n+++ f\n@@ -1 +1 @@\nbad line\n").is_err());
        assert!(parse("--- f\n+++ f\n").is_err());
    }
}
