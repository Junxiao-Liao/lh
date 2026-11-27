use std::sync::{Arc, RwLock};

use super::snapshot::Configuration;

#[derive(Clone)]
pub struct SharedConfiguration {
    inner: Arc<RwLock<Configuration>>,
}

impl SharedConfiguration {
    pub fn new(configuration: Configuration) -> Self {
        Self {
            inner: Arc::new(RwLock::new(configuration)),
        }
    }

    pub fn get(&self) -> Configuration {
        match self.inner.read() {
            Ok(configuration) => configuration.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn replace(&self, configuration: Configuration) {
        match self.inner.write() {
            Ok(mut slot) => *slot = configuration,
            Err(poisoned) => *poisoned.into_inner() = configuration,
        }
    }
}
