pub(super) const DEFAULT_MEMORY_MB: u32 = 8192;
pub(super) const MIN_DEFAULT_MEMORY_MB: u32 = 2048;

pub(super) fn clamped_default_memory_mb(host_total_mb: Option<u64>) -> u32 {
    match host_total_mb {
        Some(total_mb) => {
            let half = total_mb / 2;
            half.clamp(
                u64::from(MIN_DEFAULT_MEMORY_MB),
                u64::from(DEFAULT_MEMORY_MB),
            ) as u32
        }
        None => MIN_DEFAULT_MEMORY_MB,
    }
}

pub(super) fn parse_meminfo_total_mb(contents: &str) -> Option<u64> {
    for line in contents.lines() {
        let Some(rest) = line.strip_prefix("MemTotal:") else {
            continue;
        };
        let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
        return Some(kib / 1024);
    }
    None
}
