//! The `sandbox.*` configuration keys, owned beside the values they parse.
//! The release variant decides whether the sandbox runs at all; these keys
//! shape the guest when it does. Image, egress and limit changes apply at the
//! next turn boundary; an image change recreates the VM.

use rust_i18n::t;

use crate::configuration::{ConfigurationKey, KeyEntry};

use super::egress_hosts::normalize_host;
use super::strings::{
    INVALID_SANDBOX_COUNT, INVALID_SANDBOX_CPUS, INVALID_SANDBOX_EGRESS, INVALID_SANDBOX_IMAGE,
};

/// The built-in development image: coreutils, python, bash, git and friends.
/// `sandbox.image` selects any user image in its place.
pub const DEFAULT_IMAGE: &str = "mcr.microsoft.com/devcontainers/python:3.12-bookworm";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxImageKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxEgressKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxCpusKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxMemoryMbKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxDiskMbKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxGitNameKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxGitEmailKey;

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
        Some("2")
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
        Some("2048")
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
        Some("4096")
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

/// The resolved sandbox settings live in `settings.rs`; this file owns only
/// the key definitions the composition root registers.
pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<SandboxImageKey>(),
        KeyEntry::of::<SandboxEgressKey>(),
        KeyEntry::of::<SandboxCpusKey>(),
        KeyEntry::of::<SandboxMemoryMbKey>(),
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
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|value| *value >= 64)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_key_parses_its_own_values() {
        assert_eq!(
            SandboxImageKey::parse("alpine:3.20").unwrap(),
            "alpine:3.20"
        );
        assert!(SandboxImageKey::parse("").is_none());
        assert!(SandboxImageKey::parse("two words").is_none());
        assert_eq!(SandboxCpusKey::parse("4").unwrap(), 4);
        assert!(SandboxCpusKey::parse("0").is_none());
        assert!(SandboxCpusKey::parse("300").is_none());
        assert_eq!(SandboxMemoryMbKey::parse("1024").unwrap(), 1024);
        assert!(SandboxMemoryMbKey::parse("8").is_none());
    }

    #[test]
    fn egress_is_a_normalized_host_list() {
        assert_eq!(
            SandboxEgressKey::parse("API.github.com, example.com:443 ,api.github.com").unwrap(),
            ["api.github.com", "example.com"]
        );
        assert!(SandboxEgressKey::parse("").unwrap().is_empty());
        assert!(SandboxEgressKey::parse("not a host").is_none());
    }

    #[test]
    fn the_registered_names_match_the_key_constants() {
        let keys = config_keys();
        let names: Vec<&str> = keys.iter().map(|entry| entry.name()).collect();
        assert_eq!(
            names,
            [
                "sandbox.image",
                "sandbox.egress",
                "sandbox.cpus",
                "sandbox.memory_mb",
                "sandbox.disk_mb",
                "sandbox.git_name",
                "sandbox.git_email",
            ]
        );
    }
}