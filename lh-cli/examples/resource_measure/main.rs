//! The resource harness: drives the real lh binary in a pseudo-terminal with an
//! isolated home, workspace and local stub provider, and records machine-tagged
//! startup, active-turn and idle samples for the whole process tree.
//!
//! Run: cargo run -p lh-cli --release --example resource_measure -- --output <dir>

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod process_tree;
mod pty;
mod report;
mod sample;
mod stub;

use std::{path::PathBuf, time::{Duration, Instant}};

use pty::Pty;
use sample::{Sample, machine_tag};

const TRIALS: usize = 3;

fn main() {
    let output = std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("measurements"));
    std::fs::create_dir_all(&output).expect("create output directory");
    let binary = binary_path();
    let machine = machine_tag();
    let mut samples = Vec::new();

    for trial in 0..TRIALS {
        eprintln!("trial {}/{}", trial + 1, TRIALS);
        run_trial(&binary, trial, &machine, &mut samples);
    }

    report::write_samples(&output.join("samples.jsonl"), &samples).expect("write samples");
    report::write_report(&output.join("report.json"), &machine, &samples).expect("write report");
    eprintln!("wrote {} samples to {}", samples.len(), output.display());
}

fn binary_path() -> String {
    if let Some(path) = std::env::args().skip(1).find_map(|arg| arg.strip_prefix("--binary=").map(str::to_owned)) {
        return path;
    }
    option_env!("CARGO_BIN_EXE_lh")
        .map(str::to_owned)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().and_then(|dir| dir.parent()).map(|dir| dir.join("lh")))
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "lh".to_owned())
        })
}

fn run_trial(binary: &str, trial: usize, machine: &sample::MachineTag, samples: &mut Vec<Sample>) {
    let base = std::env::temp_dir().join(format!("lh-measure-{}-{trial}-{}", std::process::id(), nanos()));
    let home = base.join("home");
    let workspace = base.join("project");
    std::fs::create_dir_all(&home).unwrap();

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = stub::StubServer::start();
    runtime.block_on(stub::setup(&home, &workspace, server.port));

    let envs = [
        ("HOME", home.to_str().unwrap()),
        ("TERM", "xterm-256color"),
        ("LH_API_KEY_AAA_STUB", "stub-key"),
    ];
    let mut pty = Pty::spawn(binary, &envs, &workspace).expect("spawn lh");
    let pid = pty.pid();

    // Startup: time to the first composer prompt.
    let (startup, ready) = pty.read_until(">", Duration::from_secs(30));
    if !ready {
        eprintln!("warning: startup prompt not detected");
    }
    push(samples, "startup", trial, machine, "time_to_prompt", startup.as_secs_f64() * 1000.0, "ms");
    push(samples, "startup", trial, machine, "baseline_rss", process_tree::tree_rss_kb(pid) as f64, "kb");
    push(samples, "startup", trial, machine, "process_count", process_tree::tree_process_count(pid) as f64, "count");

    // Active: submit a prompt that runs a bash tool turn; track peak RSS.
    pty.write("run ls\r");
    let start = Instant::now();
    let mut peak = process_tree::tree_rss_kb(pid);
    let mut done = false;
    let mut screen = String::new();
    while start.elapsed() < Duration::from_secs(30) {
        peak = peak.max(process_tree::tree_rss_kb(pid));
        let (text, found) = pty.read_until_text("done", Duration::from_millis(100));
        screen.push_str(&text);
        if found {
            done = true;
            break;
        }
    }
    let turn_wall = start.elapsed();
    if !done {
        eprintln!("warning: turn did not complete; screen:\n{}", pty::strip_ansi(&screen));
    }
    push(samples, "active", trial, machine, "peak_rss", peak as f64, "kb");
    push(samples, "active", trial, machine, "turn_wall", turn_wall.as_secs_f64() * 1000.0, "ms");
    push(samples, "active", trial, machine, "spool_bytes", process_tree::spool_bytes(&workspace) as f64, "bytes");
    push(samples, "active", trial, machine, "remaining_children", process_tree::descendants(pid).len() as f64, "count");

    // Idle: resident memory after the turn, with no dedicated session worker.
    pty.drain(Duration::from_millis(300));
    let idle_rss = process_tree::tree_rss_kb(pid);
    pty.drain(Duration::from_millis(500));
    let idle_rss_later = process_tree::tree_rss_kb(pid);
    push(samples, "idle", trial, machine, "rss", idle_rss as f64, "kb");
    push(samples, "idle", trial, machine, "rss_drift", (idle_rss_later as f64) - (idle_rss as f64), "kb");
    push(samples, "idle", trial, machine, "process_count", process_tree::tree_process_count(pid) as f64, "count");

    pty.kill();
    let _ = std::fs::remove_dir_all(&base);
}

#[allow(clippy::too_many_arguments)]
fn push(samples: &mut Vec<Sample>, scenario: &str, trial: usize, machine: &sample::MachineTag, metric: &str, value: f64, unit: &str) {
    samples.push(Sample {
        scenario: scenario.to_owned(),
        trial,
        machine: machine.clone(),
        metric: metric.to_owned(),
        value,
        unit: unit.to_owned(),
    });
}

fn nanos() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}