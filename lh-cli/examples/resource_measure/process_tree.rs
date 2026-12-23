use std::path::Path;

pub(crate) fn rss_kb(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|line| {
        let rest = line.strip_prefix("VmRSS:")?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

pub(crate) fn children(pid: u32) -> Vec<u32> {
    let mut result: Vec<u32> = Vec::new();
    if let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) {
        for task in tasks.flatten() {
            if let Ok(text) = std::fs::read_to_string(task.path().join("children")) {
                result.extend(
                    text.split_whitespace()
                        .filter_map(|value| value.parse::<u32>().ok()),
                );
            }
        }
    }
    result
}

pub(crate) fn descendants(pid: u32) -> Vec<u32> {
    let mut all = Vec::new();
    let mut pending = vec![pid];
    while let Some(current) = pending.pop() {
        for child in children(current) {
            all.push(child);
            pending.push(child);
        }
    }
    all
}

pub(crate) fn tree_rss_kb(pid: u32) -> u64 {
    let mut total = rss_kb(pid).unwrap_or(0);
    for descendant in descendants(pid) {
        total += rss_kb(descendant).unwrap_or(0);
    }
    total
}

pub(crate) fn tree_process_count(pid: u32) -> usize {
    1 + descendants(pid).len()
}

pub(crate) fn comm(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|text| text.trim().to_owned())
}

pub(crate) fn vmm_rss_kb(pid: u32) -> u64 {
    descendants(pid)
        .iter()
        .filter(|descendant| {
            comm(**descendant).is_some_and(|name| name.contains("msb") || name.contains("libkrun"))
        })
        .filter_map(|descendant| rss_kb(*descendant))
        .sum()
}

pub(crate) fn spool_bytes(workspace: &Path) -> u64 {
    let sessions = workspace.join(".agents/sessions");
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(&sessions) {
        for entry in entries.flatten() {
            if entry.path().is_dir()
                && let Ok(files) = std::fs::read_dir(entry.path())
            {
                for file in files.flatten() {
                    total += file.metadata().map_or(0, |m| m.len());
                }
            }
        }
    }
    total
}
