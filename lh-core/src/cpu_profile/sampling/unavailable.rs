use std::{convert::Infallible, path::Path};

use crate::cpu_profile::{error::CpuProfileError, folded_stacks::SampledStack};

pub(in crate::cpu_profile) struct Sampling(Infallible);

pub(in crate::cpu_profile) fn start_sampling(
    _sample_files: &Path,
) -> Result<Sampling, CpuProfileError> {
    Err(CpuProfileError::Unavailable)
}

impl Sampling {
    pub(in crate::cpu_profile) fn finish(self) -> Result<Vec<SampledStack>, CpuProfileError> {
        match self.0 {}
    }
}

pub(in crate::cpu_profile) fn remove_sample_files() {}
