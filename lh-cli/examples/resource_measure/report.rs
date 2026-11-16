//! Raw sample and report writing: machine-tagged JSONL samples plus a JSON
//! report with per-metric medians and spread.

use std::{collections::BTreeMap, io, path::Path};

use super::sample::{MachineTag, Sample};

pub fn write_samples(path: &Path, samples: &[Sample]) -> io::Result<()> {
    let mut text = String::new();
    for sample in samples {
        text.push_str(&serde_json::to_string(sample).unwrap_or_default());
        text.push('\n');
    }
    std::fs::write(path, text)
}

pub fn write_report(path: &Path, machine: &MachineTag, samples: &[Sample]) -> io::Result<()> {
    let mut groups: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
    let mut units: BTreeMap<(String, String), String> = BTreeMap::new();
    for sample in samples {
        let key = (sample.scenario.clone(), sample.metric.clone());
        groups.entry(key.clone()).or_default().push(sample.value);
        units.insert(key, sample.unit.clone());
    }
    let mut metrics = serde_json::Map::new();
    for ((scenario, metric), mut values) in groups {
        values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = values[values.len() / 2];
        let entry = serde_json::json!({
            "median": median,
            "min": values.first().copied().unwrap_or(0.0),
            "max": values.last().copied().unwrap_or(0.0),
            "trials": values.len(),
            "unit": units.get(&(scenario.clone(), metric.clone())).cloned().unwrap_or_default(),
        });
        metrics.insert(format!("{scenario}.{metric}"), entry);
    }
    let report = serde_json::json!({ "machine": machine, "metrics": metrics });
    std::fs::write(path, serde_json::to_string_pretty(&report).unwrap_or_default())
}