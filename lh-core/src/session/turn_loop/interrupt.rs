use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use tokio_util::sync::CancellationToken;

pub(crate) struct InterruptSignal {
    requested: Arc<AtomicBool>,
    token: Mutex<CancellationToken>,
}

impl InterruptSignal {
    pub(crate) fn new(requested: Arc<AtomicBool>) -> Self {
        let token = CancellationToken::new();
        if requested.load(Ordering::Relaxed) {
            token.cancel();
        }
        Self {
            requested,
            token: Mutex::new(token),
        }
    }

    pub(crate) fn child_of(parent: &CancellationToken) -> Self {
        Self {
            requested: Arc::new(AtomicBool::new(false)),
            token: Mutex::new(parent.child_token()),
        }
    }

    pub(crate) fn request(&self) {
        let guard = self
            .token
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.requested.store(true, Ordering::Relaxed);
        guard.cancel();
    }

    pub(crate) fn reset(&self) {
        let mut guard = self
            .token
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.requested.load(Ordering::Relaxed) && !guard.is_cancelled() {
            return;
        }
        self.requested.store(false, Ordering::Relaxed);
        *guard = CancellationToken::new();
    }

    pub(crate) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Relaxed)
            || self
                .token
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_cancelled()
    }

    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.requested)
    }

    pub(crate) fn token(&self) -> CancellationToken {
        let token = self
            .token
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if self.requested.load(Ordering::Relaxed) {
            token.cancel();
        }
        token
    }
}

#[derive(Clone)]
pub struct Interrupt {
    signal: Arc<InterruptSignal>,
}

impl Interrupt {
    pub(super) fn from_signal(signal: &Arc<InterruptSignal>) -> Self {
        Self {
            signal: Arc::clone(signal),
        }
    }

    pub fn request(&self) {
        self.signal.request();
    }

    pub fn is_requested(&self) -> bool {
        self.signal.is_requested()
    }

    pub fn token(&self) -> CancellationToken {
        self.signal.token()
    }

    pub fn reset(&self) {
        self.signal.reset();
    }
}
