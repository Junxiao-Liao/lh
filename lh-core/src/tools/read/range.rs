use crate::tools::{
    files::lines,
    results::{Omission, OutputLimits, ReachedLimit},
};

#[derive(Debug, PartialEq)]
pub struct ServedBody {
    pub text: String,
    pub first_line: u64,
    pub last_line: u64,
    pub total_lines: u64,
    pub omission: Option<Omission>,
    pub whole_file: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeError {
    OffsetBeyondEof { offset: u64, total: u64 },
}

/// Serves a 1-indexed line range within both output limits, keeping whole
/// lines; a single oversized first line serves as an explicit partial cut.
pub fn serve(
    text: &str,
    offset: Option<u64>,
    limit: Option<u64>,
    limits: &OutputLimits,
) -> Result<ServedBody, RangeError> {
    let all = lines(text);
    let total = all.len() as u64;
    let start = offset.unwrap_or(1);
    if start > total {
        return Err(RangeError::OffsetBeyondEof {
            offset: start,
            total,
        });
    }
    let from = (start - 1) as usize;
    let requested = limit.unwrap_or(total - start + 1) as usize;
    let selected = &all[from..(from + requested).min(all.len())];
    let selected_bytes: u64 = selected.iter().map(|line| line.len() as u64 + 1).sum();
    let mut served = String::new();
    let mut served_lines = 0u64;
    let mut served_bytes = 0u64;
    let mut partial = false;
    let mut reached_limit = ReachedLimit::Lines;
    for (index, line) in selected.iter().enumerate() {
        let line_bytes = line.len() as u64 + 1;
        if index == 0 && line_bytes > limits.max_bytes {
            let cut = cut_at_char_boundary(line, limits.max_bytes as usize);
            served.push_str(cut);
            served_lines = 1;
            served_bytes = cut.len() as u64;
            partial = true;
            reached_limit = ReachedLimit::Bytes;
            break;
        }
        if served_lines >= limits.max_lines {
            reached_limit = ReachedLimit::Lines;
            break;
        }
        if served_bytes + line_bytes > limits.max_bytes {
            reached_limit = ReachedLimit::Bytes;
            break;
        }
        served.push_str(line);
        served.push('\n');
        served_lines += 1;
        served_bytes += line_bytes;
    }
    if !partial && served_lines > 0 {
        let last_index = from + served_lines as usize;
        let at_end = last_index >= all.len();
        if at_end && !text.ends_with('\n') {
            served.pop();
        }
    }
    let truncated = partial || served_lines < selected.len() as u64;
    let omission = truncated.then(|| Omission {
        reached_limit,
        omitted_lines: selected.len() as u64 - served_lines,
        omitted_bytes: selected_bytes - served_bytes,
        first_line_partial: partial,
    });
    Ok(ServedBody {
        text: served,
        first_line: start,
        last_line: start + served_lines - 1,
        total_lines: total,
        omission,
        whole_file: start == 1 && served_lines == total && !partial,
    })
}

fn cut_at_char_boundary(line: &str, limit: usize) -> &str {
    let mut end = limit.min(line.len());
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::results::DEFAULT_OUTPUT_LIMITS;

    fn limits(max_lines: u64, max_bytes: u64) -> OutputLimits {
        OutputLimits {
            max_lines,
            max_bytes,
        }
    }

    #[test]
    fn a_small_file_serves_whole_with_no_omission() {
        let served = serve("one\ntwo\n", None, None, &DEFAULT_OUTPUT_LIMITS).unwrap();
        assert_eq!(served.text, "one\ntwo\n");
        assert_eq!(served.first_line, 1);
        assert_eq!(served.last_line, 2);
        assert_eq!(served.total_lines, 2);
        assert!(served.whole_file);
        assert_eq!(served.omission, None);
    }

    #[test]
    fn a_range_serves_only_the_requested_lines() {
        let served = serve("a\nb\nc\nd\n", Some(2), Some(2), &DEFAULT_OUTPUT_LIMITS).unwrap();
        assert_eq!(served.text, "b\nc\n");
        assert_eq!(served.first_line, 2);
        assert_eq!(served.last_line, 3);
        assert!(!served.whole_file);
        assert_eq!(served.omission, None);
    }

    #[test]
    fn the_line_limit_keeps_the_head_and_counts_the_remainder() {
        let text: String = (1..=5).map(|n| format!("line {n}\n")).collect();
        let served = serve(&text, None, None, &limits(3, 500)).unwrap();
        assert_eq!(served.text, "line 1\nline 2\nline 3\n");
        let omission = served.omission.unwrap();
        assert_eq!(omission.reached_limit, ReachedLimit::Lines);
        assert_eq!(omission.omitted_lines, 2);
        assert!(!served.whole_file);
    }

    #[test]
    fn an_oversized_first_line_serves_as_an_explicit_partial() {
        let text = format!("{}\nshort\n", "x".repeat(100));
        let served = serve(&text, None, None, &limits(10, 40)).unwrap();
        assert_eq!(served.text, "x".repeat(40));
        let omission = served.omission.unwrap();
        assert!(omission.first_line_partial);
        assert_eq!(omission.reached_limit, ReachedLimit::Bytes);
        assert!(!served.whole_file);
    }

    #[test]
    fn a_file_without_a_trailing_newline_keeps_that_shape() {
        let served = serve("one\ntwo", None, None, &DEFAULT_OUTPUT_LIMITS).unwrap();
        assert_eq!(served.text, "one\ntwo");
        assert!(served.whole_file);
    }

    #[test]
    fn an_offset_past_the_end_is_refused() {
        assert_eq!(
            serve("one\n", Some(5), None, &DEFAULT_OUTPUT_LIMITS),
            Err(RangeError::OffsetBeyondEof {
                offset: 5,
                total: 1
            })
        );
    }
}
