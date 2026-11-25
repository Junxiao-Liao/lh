#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Provider feature checks: declarations, credentials, wire formats, catalog,
//! subscription login and the reviewer backends, all against local stubs.

mod catalog;
mod contracts;
mod credentials;
mod declarations;
mod formats;
mod login;
mod reviewer;
mod stub;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn temp_home() -> PathBuf {
    let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "lh-providers-{}-{}-{unique}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
