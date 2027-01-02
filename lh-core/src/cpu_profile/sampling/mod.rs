#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod unavailable;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod with_pprof;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) use unavailable::{Sampling, remove_sample_files, start_sampling};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use with_pprof::{Sampling, remove_sample_files, start_sampling};

pub(super) const IS_AVAILABLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));
pub(super) const SAMPLES_PER_SECOND: u16 = 99;
