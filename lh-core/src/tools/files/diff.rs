use similar::TextDiff;

/// One equal run of a line diff: old lines [old_start, old_start+len) equal
/// new lines [new_start, new_start+len).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineRun {
    pub old_start: usize,
    pub new_start: usize,
    pub len: usize,
}

pub fn line_runs(old: &str, new: &str) -> Vec<LineRun> {
    let diff = TextDiff::from_lines(old, new);
    let mut runs = Vec::new();
    for op in diff.ops() {
        if let similar::DiffOp::Equal {
            old_index,
            new_index,
            len,
        } = op
        {
            runs.push(LineRun {
                old_start: *old_index,
                new_start: *new_index,
                len: *len,
            });
        }
    }
    runs
}

pub fn unified_diff(path: &str, old: &str, new: &str) -> String {
    let diff = TextDiff::from_lines(old, new);
    let mut text = format!("--- {path}\n+++ {path}\n");
    for hunk in diff.unified_diff().context_radius(3).iter_hunks() {
        text.push_str(&hunk.to_string());
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_replacement_renders_a_unified_hunk_with_context() {
        let diff = unified_diff("a.txt", "one\ntwo\nthree\n", "one\nTWO\nthree\n");
        assert!(diff.starts_with("--- a.txt\n+++ a.txt\n"));
        assert!(diff.contains("@@"));
        assert!(diff.contains("-two\n"));
        assert!(diff.contains("+TWO\n"));
        assert!(diff.contains(" one\n"));
    }

    #[test]
    fn identical_content_has_no_hunks() {
        let diff = unified_diff("a.txt", "same\n", "same\n");
        assert_eq!(diff, "--- a.txt\n+++ a.txt\n");
    }

    #[test]
    fn equal_runs_map_old_lines_to_new_lines() {
        let runs = line_runs("a\nb\nc\n", "a\nX\nb\nc\n");
        assert!(runs.contains(&LineRun {
            old_start: 0,
            new_start: 0,
            len: 1
        }));
        assert!(runs.contains(&LineRun {
            old_start: 1,
            new_start: 2,
            len: 2
        }));
    }
}
