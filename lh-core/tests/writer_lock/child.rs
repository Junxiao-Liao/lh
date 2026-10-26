#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use crate::harness::wait_for;
use lh_core::{
    session_store::SessionId,
    writer_lock::{LockError, WriterLock},
};

pub(crate) fn hold(sessions: &str, id: &str, signals: &str) {
    let lock = child_lock(sessions, id);
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let _guard = lock.try_acquire().unwrap();
    fs::write(signals.join("ready"), b"held").unwrap();
    thread::sleep(Duration::from_secs(120));
}

pub(crate) fn release(sessions: &str, id: &str, signals: &str) {
    let lock = child_lock(sessions, id);
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let guard = lock.try_acquire().unwrap();
    fs::write(signals.join("ready"), b"held").unwrap();
    wait_for(&signals.join("release-now"), "release-now");
    guard.release();
    fs::write(signals.join("released"), b"").unwrap();
    wait_for(&signals.join("attempt-now"), "attempt-now");
    fs::File::open(lock_file_of(sessions, id))
        .map(drop)
        .unwrap();
    let outcome = match lock.try_acquire() {
        Ok(_guard) => "owned",
        Err(LockError::Busy { .. }) => "busy",
        Err(other) => {
            fs::write(
                signals.join("reattempt"),
                format!("error: {other}").as_bytes(),
            )
            .unwrap();
            return;
        }
    };
    fs::write(signals.join("reattempt"), outcome.as_bytes()).unwrap();
    thread::sleep(Duration::from_secs(120));
}

pub(crate) fn race(sessions: &str, id: &str, signals: &str) {
    let lock = child_lock(sessions, id);
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    match lock.try_acquire() {
        Ok(_guard) => {
            fs::write(signals.join("result"), b"owned").unwrap();
            thread::sleep(Duration::from_secs(120));
        }
        Err(LockError::Busy { .. }) => {
            fs::write(signals.join("result"), b"busy").unwrap();
        }
        Err(other) => {
            fs::write(signals.join("result"), format!("error: {other}").as_bytes()).unwrap();
        }
    }
}

fn child_lock(sessions: &str, id: &str) -> WriterLock {
    let id = SessionId::new(id).unwrap();
    WriterLock::for_session(Path::new(sessions), &id)
}

fn lock_file_of(sessions: &str, id: &str) -> PathBuf {
    Path::new(sessions).join(format!("{id}.db.lock"))
}
