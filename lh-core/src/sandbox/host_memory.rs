use super::memory_default::{clamped_default_memory_mb, parse_meminfo_total_mb};

pub(super) fn host_total_memory_mb() -> Option<u64> {
    let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo_total_mb(&contents)
}

pub(super) fn default_memory_mb() -> u32 {
    clamped_default_memory_mb(host_total_memory_mb())
}
