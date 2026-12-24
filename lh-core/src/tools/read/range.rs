use crate::tools::{
    files::lines,
    results::{Omission, OutputLimits, ReachedLimit},
};

#[derive(Debug, PartialEq)]
pub(crate) struct ServedBody {
    pub text: String,
    pub first_line: u64,
    pub last_line: u64,
    pub total_lines: u64,
    pub omission: Option<Omission>,
    pub whole_file: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RangeError {
    OffsetBeyondEof { offset: u64, total: u64 },
}

pub(crate) fn serve(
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
    let selected = all
        .get(from..(from + requested).min(all.len()))
        .unwrap_or_default();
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
    line.get(..end).unwrap_or_default()
}
