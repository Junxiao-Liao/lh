//! The delegation backend as a discriminated union: configuration selects
//! exactly one active backend, so the built-in catalog and the external
//! harness entries can never be active together. The inactive backend's
//! stored keys are inert payload, not a conflict.

use crate::configuration::Configuration;

use super::external::{entry::ExternalEntry, keys::SubagentsBackendKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    Lh,
    External,
}

impl BackendKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "lh" => Some(Self::Lh),
            "external" => Some(Self::External),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lh => "lh",
            Self::External => "external",
        }
    }
}

pub enum DelegationBackend {
    Lh,
    External(Vec<ExternalEntry>),
}

pub fn resolve_backend(configuration: &Configuration) -> DelegationBackend {
    match SubagentsBackendKey::resolve(configuration) {
        BackendKind::Lh => DelegationBackend::Lh,
        BackendKind::External => DelegationBackend::External(
            super::external::entry::external_entries(configuration),
        ),
    }
}

impl DelegationBackend {
    pub fn external_entry(&self, name: &str) -> Option<&ExternalEntry> {
        match self {
            Self::Lh => None,
            Self::External(entries) => entries.iter().find(|entry| entry.name == name),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn an_unconfigured_install_resolves_the_builtin_backend() {
        assert!(matches!(
            resolve_backend(&Configuration::default()),
            DelegationBackend::Lh
        ));
    }
}