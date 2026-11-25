#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use lh_core::{
    bootstrap,
    testing::entry_tree::EntryTree,
    testing::input_admission::InputAdmission,
    testing::provider::{ModelRequest, ModelResponse, Provider, ProviderError},
    testing::store::{SessionId, TimestampMs},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Fixture {
    pub(crate) root: PathBuf,
    pub(crate) sessions: PathBuf,
    pub(crate) id: SessionId,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-ownership-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let agents = lh_core::testing::project_state::ensure_state_tree(&root).unwrap();
        Self {
            root,
            sessions: agents.join("sessions"),
            id: SessionId::new("owned").unwrap(),
        }
    }

    pub(crate) async fn entries(&self) -> EntryTree {
        let database = bootstrap::open_session(&self.sessions, &self.id, TimestampMs(0))
            .await
            .unwrap();
        EntryTree::new(&database)
    }

    pub(crate) async fn inputs(&self) -> InputAdmission {
        let database = bootstrap::open_session(&self.sessions, &self.id, TimestampMs(0))
            .await
            .unwrap();
        InputAdmission::new(&database)
    }

    pub(crate) fn signal(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(crate) struct ChildProcess(Option<Child>);

impl ChildProcess {
    pub(crate) fn spawn(fixture: &Fixture, mode: &str, signals: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .arg(mode)
            .arg(&fixture.root)
            .arg(fixture.id.as_str())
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
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what} at {}", path.display());
}

#[derive(Clone)]
pub(crate) struct ResponseStub {
    pub(crate) text: &'static str,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl ResponseStub {
    pub(crate) fn new(text: &'static str) -> Self {
        Self {
            text,
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub(crate) fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for ResponseStub {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(ModelResponse {
            text: Some(self.text.into()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })
    }
}
