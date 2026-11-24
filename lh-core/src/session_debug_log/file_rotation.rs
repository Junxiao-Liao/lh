//! Pure file-size limit calculation and rotated file path/rename planning
//! for the per-session debug log (`debug.jsonl` and `debug.1..N.jsonl`).

use std::path::{Path, PathBuf};

pub const ACTIVE_LOG_NAME: &str = "debug.jsonl";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RotationBounds {
    pub max_bytes: u64,
    pub max_files: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RotationStep {
    Remove(PathBuf),
    Rename { from: PathBuf, to: PathBuf },
}

pub fn active_log_path(session_output_dir: &Path) -> PathBuf {
    session_output_dir.join(ACTIVE_LOG_NAME)
}

pub fn rotated_log_path(session_output_dir: &Path, index: u32) -> PathBuf {
    session_output_dir.join(format!("debug.{index}.jsonl"))
}

pub fn parse_rotated_index(file_name: &str) -> Option<u32> {
    let rest = file_name.strip_prefix("debug.")?.strip_suffix(".jsonl")?;
    let index = rest.parse::<u32>().ok()?;
    (index >= 1).then_some(index)
}

pub fn needs_rotation(current_bytes: u64, next_line_bytes: u64, bounds: RotationBounds) -> bool {
    current_bytes > 0 && current_bytes.saturating_add(next_line_bytes) > bounds.max_bytes
}

/// Plans the ordered file removals and renames to rotate `debug.jsonl` into
/// `debug.1.jsonl`..`debug.<max_files>.jsonl`, pruning any indices at or above
/// `bounds.max_files`.
pub fn plan_rotation(
    session_output_dir: &Path,
    bounds: RotationBounds,
    existing_indices: &[u32],
) -> Vec<RotationStep> {
    let mut steps = Vec::new();
    let mut excess: Vec<u32> = existing_indices
        .iter()
        .copied()
        .filter(|index| *index >= bounds.max_files)
        .collect();
    excess.sort_unstable();
    excess.dedup();
    for index in excess {
        steps.push(RotationStep::Remove(rotated_log_path(
            session_output_dir,
            index,
        )));
    }
    if bounds.max_files == 0 {
        steps.push(RotationStep::Remove(active_log_path(session_output_dir)));
        return steps;
    }
    for index in (1..bounds.max_files).rev() {
        if existing_indices.contains(&index) {
            steps.push(RotationStep::Rename {
                from: rotated_log_path(session_output_dir, index),
                to: rotated_log_path(session_output_dir, index + 1),
            });
        }
    }
    steps.push(RotationStep::Rename {
        from: active_log_path(session_output_dir),
        to: rotated_log_path(session_output_dir, 1),
    });
    steps
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn rotation_trigger_only_fires_past_cap_on_non_empty_file() {
        let bounds = RotationBounds {
            max_bytes: 100,
            max_files: 3,
        };
        assert!(!needs_rotation(0, 150, bounds));
        assert!(!needs_rotation(50, 50, bounds));
        assert!(needs_rotation(50, 51, bounds));
    }

    #[test]
    fn rotation_plan_shifts_existing_indices_and_drops_excess() {
        let dir = Path::new("/work/.agents/sessions/s1");
        let bounds = RotationBounds {
            max_bytes: 100,
            max_files: 3,
        };
        let steps = plan_rotation(dir, bounds, &[1, 2, 3, 4]);
        assert_eq!(
            steps,
            vec![
                RotationStep::Remove(dir.join("debug.3.jsonl")),
                RotationStep::Remove(dir.join("debug.4.jsonl")),
                RotationStep::Rename {
                    from: dir.join("debug.2.jsonl"),
                    to: dir.join("debug.3.jsonl"),
                },
                RotationStep::Rename {
                    from: dir.join("debug.1.jsonl"),
                    to: dir.join("debug.2.jsonl"),
                },
                RotationStep::Rename {
                    from: dir.join("debug.jsonl"),
                    to: dir.join("debug.1.jsonl"),
                },
            ]
        );
    }

    #[test]
    fn zero_max_files_removes_active_and_rotated_files() {
        let dir = Path::new("/work/.agents/sessions/s1");
        let bounds = RotationBounds {
            max_bytes: 100,
            max_files: 0,
        };
        let steps = plan_rotation(dir, bounds, &[1]);
        assert_eq!(
            steps,
            vec![
                RotationStep::Remove(dir.join("debug.1.jsonl")),
                RotationStep::Remove(dir.join("debug.jsonl")),
            ]
        );
    }

    #[test]
    fn parses_rotated_filenames_only() {
        assert_eq!(parse_rotated_index("debug.1.jsonl"), Some(1));
        assert_eq!(parse_rotated_index("debug.12.jsonl"), Some(12));
        assert_eq!(parse_rotated_index("debug.0.jsonl"), None);
        assert_eq!(parse_rotated_index("debug.jsonl"), None);
        assert_eq!(parse_rotated_index("bash-1.log"), None);
    }
}
