#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(unix)]
mod process_tree;
#[cfg(unix)]
mod pty;
#[cfg(unix)]
mod report;
#[cfg(unix)]
mod sample;
#[cfg(unix)]
mod stub;

#[cfg(unix)]
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(unix)]
use pty::Pty;
#[cfg(unix)]
use sample::{Sample, machine_tag};

#[cfg(unix)]
const TRIALS: usize = 3;

#[cfg(not(unix))]
fn main() {
    use std::io::Write;
    let _ = writeln!(std::io::stderr().lock(), "resource_measure requires unix");
}

#[cfg(unix)]
fn log_stderr(message: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{message}");
}

#[cfg(unix)]
fn main() {
    let output = std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with("--"))
        .map_or_else(|| PathBuf::from("measurements"), PathBuf::from);
    std::fs::create_dir_all(&output).expect("create output directory");
    let binary = binary_path();
    let machine = machine_tag();
    let sandbox = std::env::args().any(|arg| arg == "--sandbox");
    let mut samples = Vec::new();

    for trial in 0..TRIALS {
        log_stderr(&format!("trial {}/{}", trial + 1, TRIALS));
        run_trial(&binary, trial, &machine, &mut samples, sandbox, &output);
    }

    report::write_samples(&output.join("samples.jsonl"), &samples).expect("write samples");
    report::write_report(&output.join("report.json"), &machine, &samples).expect("write report");
    log_stderr(&format!(
        "wrote {} samples to {}",
        samples.len(),
        output.display()
    ));
}

#[cfg(unix)]
fn binary_path() -> String {
    if let Some(path) = std::env::args()
        .skip(1)
        .find_map(|arg| arg.strip_prefix("--binary=").map(str::to_owned))
    {
        return std::fs::canonicalize(&path)
            .expect("canonicalize --binary path")
            .display()
            .to_string();
    }
    option_env!("CARGO_BIN_EXE_lh")
        .map(str::to_owned)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| {
                    path.parent()
                        .and_then(|dir| dir.parent())
                        .map(|dir| dir.join("lh"))
                })
                .map_or_else(|| "lh".to_owned(), |path| path.display().to_string())
        })
}

#[cfg(unix)]
fn run_trial(
    binary: &str,
    trial: usize,
    machine: &sample::MachineTag,
    samples: &mut Vec<Sample>,
    sandbox: bool,
    output: &Path,
) {
    let base = std::env::temp_dir().join(format!("lhm-{}-{trial}", std::process::id()));
    let home = base.join("home");
    let workspace = base.join("project");
    std::fs::create_dir_all(&home).unwrap();
    if sandbox {
        share_sandbox_cache(&home);
    }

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

    let mut transcript = String::new();
    let ctx = TrialContext {
        pid,
        trial,
        machine,
    };
    measure_startup(&mut pty, &ctx, &mut transcript, samples);
    let turn_wall = measure_active_turn(&mut pty, &ctx, &workspace, &mut transcript, samples);
    if sandbox {
        measure_sandbox_warm(&mut pty, &ctx, turn_wall, &mut transcript, samples);
    }
    measure_idle(&mut pty, &ctx, samples);

    let _ = std::fs::write(
        output.join(format!("screen-trial{trial}.txt")),
        pty::strip_ansi(&transcript),
    );
    pty.kill();
    if sandbox {
        std::thread::sleep(Duration::from_millis(500));
        push(
            samples,
            "sandbox",
            trial,
            machine,
            "teardown_descendants",
            process_tree::descendants(pid).len() as f64,
            "count",
        );
    }
    if std::env::var_os("LH_MEASURE_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(unix)]
struct TrialContext<'a> {
    pid: u32,
    trial: usize,
    machine: &'a sample::MachineTag,
}

#[cfg(unix)]
fn measure_startup(
    pty: &mut Pty,
    ctx: &TrialContext<'_>,
    transcript: &mut String,
    samples: &mut Vec<Sample>,
) {
    let startup_start = Instant::now();
    let (startup_text, ready) = pty.read_until_text("▶", Duration::from_secs(30));
    let startup = startup_start.elapsed();
    transcript.push_str(&startup_text);
    if !ready {
        log_stderr("warning: startup prompt not detected");
    }
    push(
        samples,
        "startup",
        ctx.trial,
        ctx.machine,
        "time_to_prompt",
        startup.as_secs_f64() * 1000.0,
        "ms",
    );
    push(
        samples,
        "startup",
        ctx.trial,
        ctx.machine,
        "baseline_rss",
        process_tree::tree_rss_kb(ctx.pid) as f64,
        "kb",
    );
    push(
        samples,
        "startup",
        ctx.trial,
        ctx.machine,
        "process_count",
        process_tree::tree_process_count(ctx.pid) as f64,
        "count",
    );
}

#[cfg(unix)]
fn measure_active_turn(
    pty: &mut Pty,
    ctx: &TrialContext<'_>,
    workspace: &Path,
    transcript: &mut String,
    samples: &mut Vec<Sample>,
) -> Duration {
    pty.write("run ls\r");
    let start = Instant::now();
    let mut peak = process_tree::tree_rss_kb(ctx.pid);
    let mut done = false;
    let mut screen = String::new();
    while start.elapsed() < Duration::from_secs(30) {
        peak = peak.max(process_tree::tree_rss_kb(ctx.pid));
        let (text, found) = pty.read_until_text("done", Duration::from_millis(100));
        screen.push_str(&text);
        if found {
            done = true;
            break;
        }
    }
    let turn_wall = start.elapsed();
    transcript.push_str(&screen);
    if !done {
        log_stderr(&format!(
            "warning: turn did not complete; screen:\n{}",
            pty::strip_ansi(&screen)
        ));
    }
    push(
        samples,
        "active",
        ctx.trial,
        ctx.machine,
        "peak_rss",
        peak as f64,
        "kb",
    );
    push(
        samples,
        "active",
        ctx.trial,
        ctx.machine,
        "turn_wall",
        turn_wall.as_secs_f64() * 1000.0,
        "ms",
    );
    push(
        samples,
        "active",
        ctx.trial,
        ctx.machine,
        "spool_bytes",
        process_tree::spool_bytes(workspace) as f64,
        "bytes",
    );
    push(
        samples,
        "active",
        ctx.trial,
        ctx.machine,
        "remaining_children",
        process_tree::descendants(ctx.pid).len() as f64,
        "count",
    );
    turn_wall
}

#[cfg(unix)]
fn measure_sandbox_warm(
    pty: &mut Pty,
    ctx: &TrialContext<'_>,
    turn_wall: Duration,
    transcript: &mut String,
    samples: &mut Vec<Sample>,
) {
    push(
        samples,
        "sandbox",
        ctx.trial,
        ctx.machine,
        "guest_boot_command_ms",
        turn_wall.as_secs_f64() * 1000.0,
        "ms",
    );
    push(
        samples,
        "sandbox",
        ctx.trial,
        ctx.machine,
        "vmm_guest_rss",
        process_tree::vmm_rss_kb(ctx.pid) as f64,
        "kb",
    );
    pty.drain(Duration::from_millis(300));
    pty.write("run warm\r");
    let warm_start = Instant::now();
    let mut warm_done = false;
    while warm_start.elapsed() < Duration::from_secs(30) {
        let (text, found) = pty.read_until_text("done", Duration::from_millis(100));
        transcript.push_str(&text);
        if found {
            warm_done = true;
            break;
        }
    }
    if !warm_done {
        log_stderr("warning: warm sandbox command did not complete");
    }
    push(
        samples,
        "sandbox",
        ctx.trial,
        ctx.machine,
        "warm_command_ms",
        warm_start.elapsed().as_secs_f64() * 1000.0,
        "ms",
    );
}

#[cfg(unix)]
fn measure_idle(pty: &mut Pty, ctx: &TrialContext<'_>, samples: &mut Vec<Sample>) {
    pty.drain(Duration::from_millis(300));
    let idle_rss = process_tree::tree_rss_kb(ctx.pid);
    pty.drain(Duration::from_millis(500));
    let idle_rss_later = process_tree::tree_rss_kb(ctx.pid);
    push(
        samples,
        "idle",
        ctx.trial,
        ctx.machine,
        "rss",
        idle_rss as f64,
        "kb",
    );
    push(
        samples,
        "idle",
        ctx.trial,
        ctx.machine,
        "rss_drift",
        (idle_rss_later as f64) - (idle_rss as f64),
        "kb",
    );
    push(
        samples,
        "idle",
        ctx.trial,
        ctx.machine,
        "process_count",
        process_tree::tree_process_count(ctx.pid) as f64,
        "count",
    );
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn push(
    samples: &mut Vec<Sample>,
    scenario: &str,
    trial: usize,
    machine: &sample::MachineTag,
    metric: &str,
    value: f64,
    unit: &str,
) {
    samples.push(Sample {
        scenario: scenario.to_owned(),
        trial,
        machine: machine.clone(),
        metric: metric.to_owned(),
        value,
        unit: unit.to_owned(),
    });
}

#[cfg(unix)]
fn share_sandbox_cache(home: &Path) {
    let user_home = PathBuf::from(std::env::var("HOME").expect("HOME"));
    let shared = lh_core::api::project_state::sandbox_cache_directory(&user_home);
    std::fs::create_dir_all(&shared).unwrap();
    let trial = lh_core::api::project_state::sandbox_cache_directory(home);
    std::fs::create_dir_all(trial.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&shared, &trial).unwrap();
}
