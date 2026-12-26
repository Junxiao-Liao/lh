use std::{collections::BTreeMap, fs, path::Path};

use super::{source_files::list_source_files, types::InstallError};
use rust_i18n::t;

pub(super) fn diff_directories(base: &Path, override_dir: &Path) -> Result<String, InstallError> {
    let base_files = read_files(base)?;
    let override_files = read_files(override_dir)?;

    let mut all_paths = BTreeMap::new();
    for path in base_files.keys() {
        all_paths.insert(path.clone(), ());
    }
    for path in override_files.keys() {
        all_paths.insert(path.clone(), ());
    }

    let mut sections = Vec::new();
    for relative in all_paths.keys() {
        let left = base_files.get(relative);
        let right = override_files.get(relative);
        match (left, right) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(a), Some(b)) => {
                sections.push(render_file_diff(relative, Some(a), Some(b)));
            }
            (Some(a), None) => {
                sections.push(render_file_diff(relative, Some(a), None));
            }
            (None, Some(b)) => {
                sections.push(render_file_diff(relative, None, Some(b)));
            }
            (None, None) => {}
        }
    }
    Ok(sections.join("\n"))
}

fn read_files(directory: &Path) -> Result<BTreeMap<String, Vec<u8>>, InstallError> {
    list_source_files(directory)?
        .files
        .into_iter()
        .map(|file| {
            let bytes = fs::read(&file.location).map_err(|error| InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_READ_DIFF_FILE),
                path: file.location,
                detail: error.to_string(),
            })?;
            let name = file.relative.to_string_lossy().replace('\\', "/");
            Ok((name, bytes))
        })
        .collect()
}

fn render_file_diff(relative: &str, left: Option<&[u8]>, right: Option<&[u8]>) -> String {
    let left_text = left.map(std::str::from_utf8);
    let right_text = right.map(std::str::from_utf8);
    let (left_str, right_str) = match (left_text, right_text) {
        (Some(Ok(a)), Some(Ok(b))) => (a, b),
        (Some(Ok(a)), None) => (a, ""),
        (None, Some(Ok(b))) => ("", b),
        _ => {
            return format!(
                "--- upstream/{relative}\n+++ override/{relative}\n{}\n",
                t!(crate::extensions::strings::INSTALL_DIFF_BINARY)
            );
        }
    };
    let left_lines: Vec<&str> = left_str.lines().collect();
    let right_lines: Vec<&str> = right_str.lines().collect();
    let mut out = String::new();
    let from_label = if left.is_some() {
        format!("upstream/{relative}")
    } else {
        "/dev/null".to_owned()
    };
    let to_label = if right.is_some() {
        format!("override/{relative}")
    } else {
        "/dev/null".to_owned()
    };
    out.push_str(&format!("--- {from_label}\n+++ {to_label}\n"));
    let ops = lcs_diff(&left_lines, &right_lines);
    let mut old_line = 1usize;
    let mut new_line = 1usize;
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        if left_lines.is_empty() { 0 } else { 1 },
        left_lines.len(),
        if right_lines.is_empty() { 0 } else { 1 },
        right_lines.len()
    ));
    for op in ops {
        match op {
            DiffOp::Equal(line) => {
                out.push(' ');
                out.push_str(line);
                out.push('\n');
                old_line += 1;
                new_line += 1;
            }
            DiffOp::Remove(line) => {
                out.push('-');
                out.push_str(line);
                out.push('\n');
                old_line += 1;
            }
            DiffOp::Add(line) => {
                out.push('+');
                out.push_str(line);
                out.push('\n');
                new_line += 1;
            }
        }
    }
    let _ = (old_line, new_line);
    out
}

enum DiffOp<'a> {
    Equal(&'a str),
    Remove(&'a str),
    Add(&'a str),
}

fn lcs_diff<'a>(left: &[&'a str], right: &[&'a str]) -> Vec<DiffOp<'a>> {
    let n = left.len();
    let m = right.len();
    if n.saturating_mul(m) > 250_000 {
        let mut ops = Vec::with_capacity(n + m);
        for line in left {
            ops.push(DiffOp::Remove(line));
        }
        for line in right {
            ops.push(DiffOp::Add(line));
        }
        return ops;
    }
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    let dp_get = |table: &[Vec<usize>], r: usize, c: usize| -> usize {
        table
            .get(r)
            .and_then(|row| row.get(c))
            .copied()
            .unwrap_or(0)
    };
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let value = if left.get(i) == right.get(j) {
                dp_get(&dp, i + 1, j + 1) + 1
            } else {
                dp_get(&dp, i + 1, j).max(dp_get(&dp, i, j + 1))
            };
            if let Some(cell) = dp.get_mut(i).and_then(|row| row.get_mut(j)) {
                *cell = value;
            }
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let mut i = 0;
    let mut j = 0;
    while let (Some(&left_line), Some(&right_line)) = (left.get(i), right.get(j)) {
        if left_line == right_line {
            ops.push(DiffOp::Equal(left_line));
            i += 1;
            j += 1;
        } else if dp_get(&dp, i + 1, j) >= dp_get(&dp, i, j + 1) {
            ops.push(DiffOp::Remove(left_line));
            i += 1;
        } else {
            ops.push(DiffOp::Add(right_line));
            j += 1;
        }
    }
    for &line in left.get(i..).unwrap_or(&[]) {
        ops.push(DiffOp::Remove(line));
    }
    for &line in right.get(j..).unwrap_or(&[]) {
        ops.push(DiffOp::Add(line));
    }
    ops
}
