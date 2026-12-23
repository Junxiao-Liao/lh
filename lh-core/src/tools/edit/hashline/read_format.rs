use std::collections::BTreeSet;

pub(super) const MAX_COLUMN_BYTES: usize = 512;
const CONTEXT_RADIUS: u64 = 3;
const CONTEXT_CAP: usize = 40;

pub(crate) fn format_body(
    path: &str,
    tag: &str,
    lines: &[&str],
    first_line: u64,
) -> (String, BTreeSet<u64>) {
    let mut text = format!("[{path}#{tag}]\n");
    let mut seen = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        let number = first_line + index as u64;
        if line.len() > MAX_COLUMN_BYTES {
            let cut = cut_at_char_boundary(line, MAX_COLUMN_BYTES);
            text.push_str(&format!("{number}:{cut}...\n"));
        } else {
            text.push_str(&format!("{number}:{line}\n"));
            seen.insert(number);
        }
    }
    (text, seen)
}

pub(super) fn format_context(lines: &[&str], anchors: &[u64]) -> String {
    let mut numbers: Vec<u64> = Vec::new();
    for anchor in anchors {
        let start = anchor.saturating_sub(CONTEXT_RADIUS).max(1);
        let end = (anchor + CONTEXT_RADIUS).min(lines.len() as u64);
        for number in start..=end {
            if !numbers.contains(&number) {
                numbers.push(number);
            }
        }
    }
    numbers.sort_unstable();
    numbers.truncate(CONTEXT_CAP);
    let mut text = String::new();
    for number in numbers {
        if let Some(line) = lines.get((number - 1) as usize) {
            let cut = cut_at_char_boundary(line, MAX_COLUMN_BYTES);
            text.push_str(&format!("{number}:{cut}\n"));
        }
    }
    text
}

fn cut_at_char_boundary(line: &str, limit: usize) -> &str {
    if line.len() <= limit {
        return line;
    }
    let mut end = limit;
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}
