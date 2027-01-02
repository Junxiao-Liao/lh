use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError, mpsc},
    thread::Builder,
    time::{Duration, Instant},
};

use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::{
    diagnostics::{CpuProfileRecord, QueuedRecord, send_record},
    project_state::{UserStateRoots, current_user_state_roots},
};

use super::{
    error::CpuProfileError,
    folded_stacks::{SampledStack, fold},
    sampling::{IS_AVAILABLE, SAMPLES_PER_SECOND, Sampling, remove_sample_files, start_sampling},
};

pub const DEFAULT_CPU_PROFILE_SECONDS: u64 = 30;
pub const LONGEST_CPU_PROFILE_SECONDS: u64 = 300;

const THREAD_NAME: &str = "cpu-profile";
const LONGEST_WAIT_FOR_SAVING: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCpuProfile {
    pub id: i64,
    pub samples: u64,
    pub database: PathBuf,
}

pub type CpuProfileOutcome = Result<SavedCpuProfile, CpuProfileError>;

#[derive(Clone)]
struct RunningCpuProfile {
    ends_at: Instant,
    stop: CancellationToken,
    outcome: watch::Receiver<Option<CpuProfileOutcome>>,
}

static RUNNING: Mutex<Option<RunningCpuProfile>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<RunningCpuProfile>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn start_cpu_profile(duration: Duration) -> Result<(), CpuProfileError> {
    if !IS_AVAILABLE {
        return Err(CpuProfileError::Unavailable);
    }
    let mut running = running();
    if let Some(profile) = running.as_ref() {
        let left = profile.ends_at.saturating_duration_since(Instant::now());
        return Err(CpuProfileError::AlreadyRunning {
            seconds_left: left.as_millis().div_ceil(1000) as u64,
        });
    }
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let (finished, outcome) = watch::channel(None);
    let (started, is_started) = mpsc::channel();
    let not_started = |detail: String| CpuProfileError::NotStarted { detail };
    Builder::new()
        .name(THREAD_NAME.to_owned())
        .spawn(move || {
            let outcome = record(duration, &stopped, &started);
            let _ = finished.send(Some(outcome));
        })
        .map_err(|error| not_started(error.to_string()))?;
    is_started
        .recv()
        .map_err(|error| not_started(error.to_string()))??;
    *running = Some(RunningCpuProfile {
        ends_at: Instant::now() + duration,
        stop,
        outcome,
    });
    Ok(())
}

pub async fn cpu_profile_outcome() -> Option<CpuProfileOutcome> {
    let mut profile = running().clone()?;
    let outcome = profile
        .outcome
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|outcome| outcome.clone());
    *running() = None;
    outcome
}

pub fn finish_cpu_profile() -> Option<CpuProfileOutcome> {
    let outcome = stop_running_profile();
    remove_sample_files();
    outcome
}

fn stop_running_profile() -> Option<CpuProfileOutcome> {
    running().as_ref()?.stop.cancel();
    runtime().ok()?.block_on(cpu_profile_outcome())
}

fn runtime() -> Result<tokio::runtime::Runtime, CpuProfileError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|error| CpuProfileError::NotStarted {
            detail: error.to_string(),
        })
}

fn record(
    duration: Duration,
    stopped: &CancellationToken,
    started: &mpsc::Sender<Result<(), CpuProfileError>>,
) -> CpuProfileOutcome {
    let roots = current_user_state_roots();
    let begun = runtime().and_then(|runtime| {
        start_sampling(&roots.staging_dir()).map(|sampling| (runtime, sampling))
    });
    let (runtime, sampling) = match begun {
        Ok(begun) => begun,
        Err(error) => {
            let _ = started.send(Err(error.clone()));
            return Err(error);
        }
    };
    let _ = started.send(Ok(()));
    runtime.block_on(sample_and_save(duration, stopped, sampling, &roots))
}

async fn sample_and_save(
    duration: Duration,
    stopped: &CancellationToken,
    sampling: Sampling,
    roots: &UserStateRoots,
) -> CpuProfileOutcome {
    let started = Instant::now();
    let started_at_ms = chrono::Utc::now().timestamp_millis();
    let _ = tokio::time::timeout(duration, stopped.cancelled()).await;
    let lasted = started.elapsed();
    let stacks = sampling.finish()?;
    save(started_at_ms, lasted, stacks, roots.log_database()).await
}

async fn save(
    started_at_ms: i64,
    duration: Duration,
    stacks: Vec<SampledStack>,
    database: PathBuf,
) -> CpuProfileOutcome {
    let folded = fold(stacks);
    let (saved_as, saved) = oneshot::channel();
    send_record(QueuedRecord::CpuProfile(CpuProfileRecord {
        started_at_ms,
        duration,
        samples_per_second: i64::from(SAMPLES_PER_SECOND),
        samples: folded.samples,
        stacks: folded.text,
        saved_as,
    }));
    match tokio::time::timeout(LONGEST_WAIT_FOR_SAVING, saved).await {
        Ok(Ok(id)) => Ok(SavedCpuProfile {
            id,
            samples: folded.samples,
            database,
        }),
        _ => Err(CpuProfileError::NotSaved { path: database }),
    }
}
