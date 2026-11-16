//! User-level path resolution from the environment. The home directory anchors
//! the user configuration, credential and extension stores.

use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}