#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use lh_core::{session_store::SessionId, writer_lock::WriterLock};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Fixture(PathBuf);

impl Fixture {
    pub(crate) fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-writer-lock-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(root.join(".agents/sessions")).unwrap();
        Self(root)
    }

    pub(crate) fn sessions(&self) -> PathBuf {
        self.0.join(".agents/sessions")
    }

    pub(crate) fn signal(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub(crate) fn lock(&self, id: &str) -> WriterLock {
        let id = SessionId::new(id).unwrap();
        WriterLock::for_session(&self.sessions(), &id)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct ChildProcess(Option<Child>);

impl ChildProcess {
    pub(crate) fn spawn(fixture: &Fixture, mode: &str, id: &str, signals: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .arg(mode)
            .arg(fixture.sessions())
            .arg(id)
            .arg(fixture.signal(signals))
            .spawn()
            .unwrap();
        Self(Some(child))
    }

    pub(crate) fn stop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn wait_for(path: &Path, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if path.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what} at {}", path.display());
}
