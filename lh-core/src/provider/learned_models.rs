use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

#[derive(Default)]
struct LearnedModel {
    output_limit: Option<u64>,
    format: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct LearnedModels(Mutex<HashMap<String, LearnedModel>>);

impl LearnedModels {
    fn models(&self) -> MutexGuard<'_, HashMap<String, LearnedModel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn output_limit(&self, model: &str) -> Option<u64> {
        self.models().get(model)?.output_limit
    }

    pub(super) fn remember_output_limit(&self, model: &str, limit: u64) {
        self.models()
            .entry(model.to_owned())
            .or_default()
            .output_limit = Some(limit);
    }

    pub(super) fn format(&self, model: &str) -> Option<&'static str> {
        self.models().get(model)?.format
    }

    pub(super) fn remember_format(&self, model: &str, format: &'static str) {
        self.models().entry(model.to_owned()).or_default().format = Some(format);
    }
}
