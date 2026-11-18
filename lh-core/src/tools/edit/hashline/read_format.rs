use std::collections::BTreeSet;

pub const MAX_COLUMN_BYTES: usize = 512;
const CONTEXT_RADIUS: u64 = 3;
const CONTEXT_CAP: usize = 40;

/// The hashline read body: a `[path#TAG]` header and `N:line` rows. A row
/// wider than the column limit is cut and marked, and a cut row is not seen.
pub fn format_body(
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

/// Numbered live context around the given anchors, for a rejection diagnostic.
pub fn format_context(lines: &[&str], anchors: &[u64]) -> String {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn numbered_rows_record_seen_lines_and_cuts_do_not() {
        let wide = "x".repeat(600);
        let lines = vec!["one", wide.as_str(), "three"];
        let (text, seen) = format_body("a.txt", "AB12", &lines, 5);
        assert!(text.starts_with("[a.txt#AB12]\n5:one\n"));
        assert!(text.contains("6:"));
        assert!(text.contains("...\n"));
        assert!(text.ends_with("7:three\n"));
        assert_eq!(seen, BTreeSet::from([5, 7]));
    }

    #[test]
    fn context_reveals_numbered_neighbors_of_each_anchor() {
        let lines: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
        let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
        let text = format_context(&borrowed, &[10]);
        assert!(text.contains("7:line 7\n"));
        assert!(text.contains("10:line 10\n"));
        assert!(text.contains("13:line 13\n"));
        assert!(!text.contains("6:line 6"));
    }
}
