use std::{sync::LazyLock, thread::available_parallelism};

use sysinfo::{MemoryRefreshKind, RefreshKind, System};

const BYTES_PER_MIB: u64 = 1024 * 1024;
const SMALLEST_DEFAULT_MEMORY_MB: u32 = 2048;
const MEMORY_MB_ON_AN_UNKNOWN_HOST: u32 = 4096;
const PROCESSORS_ON_AN_UNKNOWN_HOST: u8 = 2;
const MOST_PROCESSORS_OF_THE_GUEST_KERNEL: u8 = 64;

static DEFAULT_MEMORY_MB: LazyLock<u32> = LazyLock::new(|| {
    let memory = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
    half_of_the_host(System::new_with_specifics(memory).total_memory() / BYTES_PER_MIB)
});

static DEFAULT_CPUS: LazyLock<u8> = LazyLock::new(|| {
    available_parallelism().map_or(PROCESSORS_ON_AN_UNKNOWN_HOST, |processors| {
        u8::try_from(processors.get())
            .unwrap_or(u8::MAX)
            .min(MOST_PROCESSORS_OF_THE_GUEST_KERNEL)
    })
});

pub(super) fn default_memory_mb() -> u32 {
    *DEFAULT_MEMORY_MB
}

pub(super) fn default_cpus() -> u8 {
    *DEFAULT_CPUS
}

fn half_of_the_host(host_memory_mb: u64) -> u32 {
    match host_memory_mb {
        0 => MEMORY_MB_ON_AN_UNKNOWN_HOST,
        total => u32::try_from(total / 2)
            .unwrap_or(u32::MAX)
            .max(SMALLEST_DEFAULT_MEMORY_MB),
    }
}
