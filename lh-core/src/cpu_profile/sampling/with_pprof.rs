use std::{
    path::Path,
    sync::{Mutex, PoisonError},
};

use pprof::{Frames, ProfilerGuard, ProfilerGuardBuilder};

use crate::{
    cpu_profile::{error::CpuProfileError, folded_stacks::SampledStack},
    project_state::StagingDirectory,
};

use super::SAMPLES_PER_SECOND;

const LIBRARIES_WITHOUT_SAMPLES: [&str; 1] = ["libgcc_s"];
const NAME_OF_UNNAMED_THREADS: &str = "thread";

static SAMPLE_FILES: Mutex<Option<StagingDirectory>> = Mutex::new(None);

pub(in crate::cpu_profile) struct Sampling(ProfilerGuard<'static>);

pub(in crate::cpu_profile) fn start_sampling(
    sample_files: &Path,
) -> Result<Sampling, CpuProfileError> {
    keep_sample_files_in(sample_files).map_err(|error| not_started(&error))?;
    ProfilerGuardBuilder::default()
        .frequency(i32::from(SAMPLES_PER_SECOND))
        .blocklist(&LIBRARIES_WITHOUT_SAMPLES)
        .build()
        .map(Sampling)
        .map_err(|error| not_started(&error))
}

fn not_started(error: &dyn std::error::Error) -> CpuProfileError {
    CpuProfileError::NotStarted {
        detail: error.to_string(),
    }
}

fn keep_sample_files_in(root: &Path) -> std::io::Result<()> {
    let mut kept = SAMPLE_FILES.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.is_none() {
        let directory = StagingDirectory::create(root)?;
        let _ = tempfile::env::override_temp_dir(directory.path());
        *kept = Some(directory);
    }
    Ok(())
}

pub(in crate::cpu_profile) fn remove_sample_files() {
    let directory = SAMPLE_FILES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    drop(directory);
}

impl Sampling {
    pub(in crate::cpu_profile) fn finish(self) -> Result<Vec<SampledStack>, CpuProfileError> {
        let report = self
            .0
            .report()
            .build()
            .map_err(|error| CpuProfileError::NotRead {
                detail: error.to_string(),
            })?;
        Ok(report
            .data
            .iter()
            .map(|(frames, samples)| SampledStack {
                thread: thread_name(frames),
                functions_from_outer_to_inner: function_names(frames),
                samples: u64::try_from(*samples).unwrap_or(0),
            })
            .collect())
    }
}

fn thread_name(frames: &Frames) -> String {
    let is_number = frames.thread_name.bytes().all(|byte| byte.is_ascii_digit());
    if is_number {
        NAME_OF_UNNAMED_THREADS.to_owned()
    } else {
        frames.thread_name.clone()
    }
}

fn function_names(frames: &Frames) -> Vec<String> {
    frames
        .frames
        .iter()
        .rev()
        .flat_map(|inlined| inlined.iter().rev().map(pprof::Symbol::name))
        .collect()
}
