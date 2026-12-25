use rust_i18n::t;

use super::{
    exact::{FreshSpan, fresh_span, span_label},
    strings::{
        EDIT_DIFF_AMBIGUOUS, EDIT_DIFF_CONTEXT, EDIT_DIFF_HEADER_OR_HUNK_EXPECTED,
        EDIT_DIFF_HEADER_WITHOUT_PAIR, EDIT_DIFF_HUNK_HEADER_MALFORMED,
        EDIT_DIFF_HUNK_HEADER_WITHOUT_RANGE, EDIT_DIFF_HUNK_OUTSIDE_SECTION,
        EDIT_DIFF_HUNK_START_NOT_A_NUMBER, EDIT_DIFF_LINE_EXPECTED,
        EDIT_DIFF_NEW_FILE_HEADER_EXPECTED, EDIT_DIFF_PARSE, EDIT_DIFF_SECTION_WITHOUT_HUNKS,
        EDIT_DIFF_WITHOUT_SECTIONS, EDIT_NO_CHANGE,
    },
};
use crate::tools::files::lines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FilePatch {
    pub path: String,
    pub create: bool,
    pub delete: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Hunk {
    pub old_start: usize,
    pub old_lines: Vec<String>,
    pub new_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PatchError {
    Parse { line: usize, detail: String },
    ContextNotFound { index: usize, span: FreshSpan },
    Ambiguous { index: usize, count: usize },
    NoChange,
}

impl PatchError {
    pub(super) fn message(&self, path: &str) -> String {
        match self {
            Self::Parse { line, detail } => {
                t!(EDIT_DIFF_PARSE, line = line, detail = detail.as_str())
            }
            Self::ContextNotFound { index, span } => t!(
                EDIT_DIFF_CONTEXT,
                index = index + 1,
                path = path,
                label = span_label(span).as_str(),
                span = span.body.as_str()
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

pub(super) fn parse(diff: &str) -> Result<Vec<FilePatch>, PatchError> {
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
                .ok_or_else(|| parse_error(number, EDIT_DIFF_HEADER_WITHOUT_PAIR))?;
            let new_path = new_line
                .strip_prefix("+++ ")
                .ok_or_else(|| parse_error(number + 1, EDIT_DIFF_NEW_FILE_HEADER_EXPECTED))?;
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
                return Err(parse_error(number, EDIT_DIFF_HUNK_OUTSIDE_SECTION));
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
                return Err(parse_error(number, EDIT_DIFF_LINE_EXPECTED));
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        return Err(parse_error(number, EDIT_DIFF_HEADER_OR_HUNK_EXPECTED));
    }
    flush_hunk(&mut hunk, &mut current, diff.lines().count())?;
    files.extend(current);
    if files.is_empty() {
        return Err(parse_error(1, EDIT_DIFF_WITHOUT_SECTIONS));
    }
    for file in &files {
        if file.hunks.is_empty() && !file.create && !file.delete {
            return Err(parse_error(1, EDIT_DIFF_SECTION_WITHOUT_HUNKS));
        }
    }
    Ok(files)
}

pub(super) fn apply(text: &str, hunks: &[Hunk]) -> Result<String, PatchError> {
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
                span: fresh_span(
                    text,
                    hunk.old_lines
                        .iter()
                        .find_map(|line| (!line.trim().is_empty()).then_some(line.as_str())),
                    Some(hint + 1),
                ),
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

fn seek(lines: &[String], target: &[String], hint: usize) -> Option<(usize, usize)> {
    for pass in [MatchPass::Exact, MatchPass::TrimEnd, MatchPass::TrimBoth] {
        let matches: Vec<usize> = (0..=lines.len().saturating_sub(target.len()))
            .filter(|start| {
                lines
                    .get(*start..*start + target.len())
                    .is_some_and(|slice| {
                        slice
                            .iter()
                            .zip(target)
                            .all(|(line, wanted)| pass.equal(line, wanted))
                    })
            })
            .collect();
        match matches.as_slice() {
            [] => continue,
            &[position] => return Some((position, 1)),
            &[first, ..] => {
                if pass == MatchPass::Exact && matches.contains(&hint) {
                    return Some((hint, 1));
                }
                return Some((first, matches.len()));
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
            .ok_or_else(|| parse_error(number, EDIT_DIFF_HUNK_OUTSIDE_SECTION))?;
        file.hunks.push(active);
    }
    Ok(())
}

fn parse_hunk_header(header: &str, number: usize) -> Result<Hunk, PatchError> {
    let header = header
        .split("@@")
        .next()
        .ok_or_else(|| parse_error(number, EDIT_DIFF_HUNK_HEADER_MALFORMED))?;
    let old = header
        .split_whitespace()
        .find(|part| part.starts_with('-'))
        .ok_or_else(|| parse_error(number, EDIT_DIFF_HUNK_HEADER_WITHOUT_RANGE))?;
    let start = old
        .trim_start_matches('-')
        .split(',')
        .next()
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| parse_error(number, EDIT_DIFF_HUNK_START_NOT_A_NUMBER))?;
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
        detail: t!(detail).to_string(),
    }
}
