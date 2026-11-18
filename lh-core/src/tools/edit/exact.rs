use rust_i18n::t;

use super::strings::{EDIT_DUPLICATE, EDIT_NO_CHANGE, EDIT_NOT_FOUND, EDIT_OVERLAP};
use crate::tools::files::lines;

const SPAN_LINE_CAP: usize = 40;
const SPAN_BYTE_CAP: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub old_text: String,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExactError {
    NotFound { index: usize, span: String },
    Duplicate { index: usize, count: usize },
    Overlap { first: usize, second: usize },
    NoChange,
    WholeFileUnread,
}

impl ExactError {
    pub fn message(&self, path: &str) -> String {
        match self {
            Self::NotFound { index, span } => t!(
                EDIT_NOT_FOUND,
                index = index + 1,
                path = path,
                span = span.as_str()
            ),
            Self::Duplicate { index, count } => {
                t!(
                    EDIT_DUPLICATE,
                    index = index + 1,
                    count = count,
                    path = path
                )
            }
            Self::Overlap { first, second } => {
                t!(
                    EDIT_OVERLAP,
                    first = first + 1,
                    second = second + 1,
                    path = path
                )
            }
            Self::NoChange => t!(EDIT_NO_CHANGE, path = path),
            Self::WholeFileUnread => t!(super::super::strings::WHOLE_FILE_UNREAD, path = path),
        }
        .to_string()
    }
}

/// Resolves every replacement against one original text: unique matches only,
/// disjoint spans, and a whole-file replacement only against a full read.
pub fn resolve(
    text: &str,
    replacements: &[Replacement],
    whole_file_read: bool,
) -> Result<String, ExactError> {
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    for (index, replacement) in replacements.iter().enumerate() {
        let old = normalize_target(&replacement.old_text);
        if old == text && !whole_file_read {
            return Err(ExactError::WholeFileUnread);
        }
        let mut positions = occurrences(text, &old);
        if positions.is_empty()
            && let Some(trimmed) = old.strip_suffix('\n')
            && text.ends_with(trimmed)
        {
            positions.push(text.len() - trimmed.len());
        }
        match positions.len() {
            0 => {
                return Err(ExactError::NotFound {
                    index,
                    span: fresh_span(text),
                });
            }
            1 => {
                let end = (positions[0] + old.len()).min(text.len());
                if positions[0] == 0 && end == text.len() && !whole_file_read {
                    return Err(ExactError::WholeFileUnread);
                }
                spans.push((positions[0], end, index))
            }
            count => return Err(ExactError::Duplicate { index, count }),
        }
    }
    let mut ordered = spans.clone();
    ordered.sort_by_key(|(start, _, _)| *start);
    for pair in ordered.windows(2) {
        if pair[1].0 < pair[0].1 {
            let first = pair[0].2.min(pair[1].2);
            let second = pair[0].2.max(pair[1].2);
            return Err(ExactError::Overlap { first, second });
        }
    }
    spans.sort_by_key(|(start, _, _)| *start);
    let mut result = text.to_owned();
    for (start, end, index) in spans.into_iter().rev() {
        result.replace_range(start..end, &replacements[index].new_text);
    }
    if result == text {
        return Err(ExactError::NoChange);
    }
    Ok(result)
}

/// A bounded fresh span of the current content, returned with a missing-target
/// rejection so the model can repair without a full re-read.
pub fn fresh_span(text: &str) -> String {
    let mut span = String::new();
    for line in lines(text).into_iter().take(SPAN_LINE_CAP) {
        if span.len() + line.len() + 1 > SPAN_BYTE_CAP {
            break;
        }
        span.push_str(line);
        span.push('\n');
    }
    span
}

fn normalize_target(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn occurrences(text: &str, target: &str) -> Vec<usize> {
    if target.is_empty() {
        return Vec::new();
    }
    let mut positions = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find(target) {
        positions.push(from + found);
        from += found + 1;
    }
    positions
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn replacement(old: &str, new: &str) -> Replacement {
        Replacement {
            old_text: old.to_owned(),
            new_text: new.to_owned(),
        }
    }

    #[test]
    fn disjoint_replacements_resolve_against_the_original() {
        let text = "alpha\nbeta\ngamma\n";
        let result = resolve(
            text,
            &[replacement("beta", "BETA"), replacement("gamma", "GAMMA")],
            false,
        )
        .unwrap();
        assert_eq!(result, "alpha\nBETA\nGAMMA\n");
    }

    #[test]
    fn an_insertion_above_a_target_does_not_shift_the_resolution() {
        let text = "one\ntwo\n";
        let result = resolve(
            text,
            &[replacement("one", "zero\none"), replacement("two", "TWO")],
            false,
        )
        .unwrap();
        assert_eq!(result, "zero\none\nTWO\n");
    }

    #[test]
    fn missing_duplicate_and_overlap_are_distinct_rejections() {
        let text = "dup\ndup\nother\n";
        assert!(matches!(
            resolve(text, &[replacement("absent", "x")], false),
            Err(ExactError::NotFound { .. })
        ));
        assert!(matches!(
            resolve(text, &[replacement("dup", "x")], false),
            Err(ExactError::Duplicate { count: 2, .. })
        ));
        assert!(matches!(
            resolve(
                "abcdef\n",
                &[replacement("abcd", "x"), replacement("cdef", "y")],
                false
            ),
            Err(ExactError::Overlap { .. })
        ));
        assert!(matches!(
            resolve("same\n", &[replacement("same", "same")], false),
            Err(ExactError::NoChange)
        ));
    }

    #[test]
    fn overlapping_occurrences_count_as_ambiguous() {
        assert!(matches!(
            resolve("aaa\n", &[replacement("aa", "x")], false),
            Err(ExactError::Duplicate { count: 2, .. })
        ));
    }

    #[test]
    fn a_whole_file_replacement_requires_a_full_read() {
        let text = "whole\nfile\n";
        assert!(matches!(
            resolve(text, &[replacement(text, "new\n")], false),
            Err(ExactError::WholeFileUnread)
        ));
        assert_eq!(
            resolve(text, &[replacement(text, "new\n")], true).unwrap(),
            "new\n"
        );
    }

    #[test]
    fn crlf_targets_match_normalized_content() {
        let result = resolve("a\nb\n", &[replacement("a\r\nb", "x")], false).unwrap();
        assert_eq!(result, "x\n");
    }

    #[test]
    fn the_fresh_span_is_bounded() {
        let text: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let span = fresh_span(&text);
        assert!(span.starts_with("line 0\n"));
        assert!(span.len() <= SPAN_BYTE_CAP);
        assert!(span.lines().count() <= SPAN_LINE_CAP);
    }
}
