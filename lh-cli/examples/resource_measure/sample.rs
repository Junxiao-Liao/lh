//! The sample vocabulary: one machine-tagged measurement per scenario trial.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct MachineTag {
    pub hostname: String,
    pub os: String,
    pub kernel: String,
    pub cpu: String,
    pub cores: usize,
    pub memory_kb: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sample {
    pub scenario: String,
    pub trial: usize,
    pub machine: MachineTag,
    pub metric: String,
    pub value: f64,
    pub unit: String,
}

pub fn machine_tag() -> MachineTag {
    MachineTag {
        hostname: read_trim("/proc/sys/kernel/hostname").unwrap_or_else(|| "unknown".to_owned()),
        os: std::env::consts::OS.to_owned(),
        kernel: read_trim("/proc/sys/kernel/osrelease").unwrap_or_else(|| "unknown".to_owned()),
        cpu: cpu_model(),
        cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        memory_kb: memory_total_kb(),
    }
}

fn read_trim(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|text| text.trim().to_owned())
}

fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("model name"))
                .and_then(|line| line.split(':').nth(1))
                .map(|value| value.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn memory_total_kb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("MemTotal"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
        .unwrap_or(0)
}