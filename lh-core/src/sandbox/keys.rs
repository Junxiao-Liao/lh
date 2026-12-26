use rust_i18n::t;

use crate::configuration::{ConfigurationKey, KeyEntry};

use super::egress_hosts::normalize_host;
use super::host_resources::{default_cpus, default_memory_mb};
use super::strings::{
    INVALID_SANDBOX_COUNT, INVALID_SANDBOX_CPUS, INVALID_SANDBOX_EGRESS, INVALID_SANDBOX_IMAGE,
};

pub const DEFAULT_IMAGE: &str = "mcr.microsoft.com/devcontainers/python:3.12-bookworm";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxImageKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxEgressKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxCpusKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxMemoryMbKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxDiskMbKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxGitNameKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxGitEmailKey;

impl ConfigurationKey for SandboxImageKey {
    const NAME: &'static str = "sandbox.image";
    type Value = String;
    fn parse(text: &str) -> Option<String> {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
            return None;
        }
        Some(trimmed.to_owned())
    }
    fn default_text() -> Option<&'static str> {
        Some(DEFAULT_IMAGE)
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_IMAGE, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxEgressKey {
    const NAME: &'static str = "sandbox.egress";
    type Value = Vec<String>;
    fn parse(text: &str) -> Option<Vec<String>> {
        parse_egress(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_EGRESS, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxCpusKey {
    const NAME: &'static str = "sandbox.cpus";
    type Value = u8;
    fn parse(text: &str) -> Option<u8> {
        text.trim().parse::<u8>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_CPUS, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxMemoryMbKey {
    const NAME: &'static str = "sandbox.memory_mb";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        parse_mebibytes(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_COUNT, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxDiskMbKey {
    const NAME: &'static str = "sandbox.disk_mb";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        parse_mebibytes(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("65536")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_COUNT, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxGitNameKey {
    const NAME: &'static str = "sandbox.git_name";
    type Value = String;
    fn parse(text: &str) -> Option<String> {
        Some(text.trim().to_owned())
    }
    fn default_text() -> Option<&'static str> {
        Some("")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_IMAGE, value = value).to_string()
    }
}

impl ConfigurationKey for SandboxGitEmailKey {
    const NAME: &'static str = "sandbox.git_email";
    type Value = String;
    fn parse(text: &str) -> Option<String> {
        Some(text.trim().to_owned())
    }
    fn default_text() -> Option<&'static str> {
        Some("")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_SANDBOX_IMAGE, value = value).to_string()
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<SandboxImageKey>(),
        KeyEntry::of::<SandboxEgressKey>().when_unreadable(""),
        KeyEntry::dynamic(
            SandboxCpusKey::NAME.to_owned(),
            Some(default_cpus().to_string()),
            |text| SandboxCpusKey::parse(text).is_some(),
            SandboxCpusKey::invalid_message,
        ),
        KeyEntry::dynamic(
            SandboxMemoryMbKey::NAME.to_owned(),
            Some(default_memory_mb().to_string()),
            |text| SandboxMemoryMbKey::parse(text).is_some(),
            SandboxMemoryMbKey::invalid_message,
        ),
        KeyEntry::of::<SandboxDiskMbKey>(),
        KeyEntry::of::<SandboxGitNameKey>(),
        KeyEntry::of::<SandboxGitEmailKey>(),
    ]
}

fn parse_egress(text: &str) -> Option<Vec<String>> {
    let mut hosts = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        hosts.push(normalize_host(part)?);
    }
    hosts.sort();
    hosts.dedup();
    Some(hosts)
}

fn parse_mebibytes(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok().filter(|value| *value >= 64)
}
