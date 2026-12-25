use std::path::{Path, PathBuf};

pub(crate) const ACTIVE_LOG_NAME: &str = "debug.jsonl";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RotationBounds {
    pub max_bytes: u64,
    pub max_files: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RotationStep {
    Remove(PathBuf),
    Rename { from: PathBuf, to: PathBuf },
}

pub(crate) fn active_log_path(session_output_dir: &Path) -> PathBuf {
    session_output_dir.join(ACTIVE_LOG_NAME)
}

pub(crate) fn rotated_log_path(session_output_dir: &Path, index: u32) -> PathBuf {
    session_output_dir.join(format!("debug.{index}.jsonl"))
}

pub(crate) fn parse_rotated_index(file_name: &str) -> Option<u32> {
    let rest = file_name.strip_prefix("debug.")?.strip_suffix(".jsonl")?;
    let index = rest.parse::<u32>().ok()?;
    (index >= 1).then_some(index)
}

pub(crate) fn needs_rotation(
    current_bytes: u64,
    next_line_bytes: u64,
    bounds: RotationBounds,
) -> bool {
    current_bytes > 0 && current_bytes.saturating_add(next_line_bytes) > bounds.max_bytes
}

pub(crate) fn plan_rotation(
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
