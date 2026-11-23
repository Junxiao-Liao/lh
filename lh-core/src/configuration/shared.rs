use std::sync::{Arc, RwLock};

use super::snapshot::Configuration;

/// A live view of the effective configuration for engine consumers: the
/// frontend replaces the snapshot after every write, and a tool resolves its
/// keys per call rather than freezing them at assembly.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::configuration::{ConfigurationKey, KeyEntry, resolution};

    #[derive(Clone, Copy)]
    struct TestKey;
    impl ConfigurationKey for TestKey {
        const NAME: &'static str = "test.key";
        type Value = String;
        fn parse(text: &str) -> Option<String> {
            Some(text.to_owned())
        }
        fn default_text() -> Option<&'static str> {
            Some("default")
        }
        fn invalid_message(_value: &str) -> String {
            String::new()
        }
    }

    fn snapshot(value: &str) -> Configuration {
        resolution::resolve(
            &[("test.key".to_owned(), value.to_owned())],
            &[],
            &[KeyEntry::of::<TestKey>()],
            &[],
        )
    }

    #[test]
    fn a_replacement_is_visible_to_later_reads() {
        let shared = SharedConfiguration::new(snapshot("one"));
        assert_eq!(shared.get().resolved_text("test.key"), Some("one"));
        shared.replace(snapshot("two"));
        assert_eq!(shared.get().resolved_text("test.key"), Some("two"));
    }
}
