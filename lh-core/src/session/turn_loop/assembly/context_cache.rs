use std::sync::{Arc, Mutex, MutexGuard};

use super::system_prefix::SystemPrefix;
use crate::entry_tree::{EntryOrdinal, MessageEntry};

struct CachedEntries {
    leaf: EntryOrdinal,
    entries: Arc<Vec<MessageEntry>>,
}

#[derive(Default)]
struct CacheInner {
    entries: Option<CachedEntries>,
    system_prefix: Option<SystemPrefix>,
    reasoning_rejected_until: Option<EntryOrdinal>,
}

#[derive(Default)]
pub(in crate::session::turn_loop) struct SessionContextCache {
    inner: Mutex<CacheInner>,
}

impl SessionContextCache {
    pub(in crate::session::turn_loop) fn push_entry(&self, entry: MessageEntry) {
        let mut inner = self.lock();
        let Some(cached) = &mut inner.entries else {
            return;
        };
        if entry.parent == Some(cached.leaf) {
            cached.leaf = entry.ordinal;
            Arc::make_mut(&mut cached.entries).push(entry);
        } else {
            inner.entries = None;
        }
    }

    pub(in crate::session::turn_loop) fn entries_until(
        &self,
        leaf: EntryOrdinal,
    ) -> Option<Arc<Vec<MessageEntry>>> {
        self.lock()
            .entries
            .as_ref()
            .filter(|cached| cached.leaf == leaf)
            .map(|cached| Arc::clone(&cached.entries))
    }

    pub(in crate::session::turn_loop) fn store_entries(
        &self,
        leaf: EntryOrdinal,
        entries: Arc<Vec<MessageEntry>>,
    ) {
        self.lock().entries = Some(CachedEntries { leaf, entries });
    }

    pub(in crate::session::turn_loop) fn forget_entries(&self) {
        self.lock().entries = None;
    }

    pub(in crate::session::turn_loop) fn forget_system_prefix(&self) {
        self.lock().system_prefix = None;
    }

    pub(super) fn system_prefix(&self) -> Option<SystemPrefix> {
        self.lock().system_prefix.clone()
    }

    pub(super) fn store_system_prefix(&self, prefix: SystemPrefix) {
        self.lock().system_prefix = Some(prefix);
    }

    pub(super) fn update_system_prefix(&self, change: impl FnOnce(&mut SystemPrefix)) {
        if let Some(prefix) = &mut self.lock().system_prefix {
            change(prefix);
        }
    }

    pub(super) fn reasoning_rejected_until(&self) -> Option<EntryOrdinal> {
        self.lock().reasoning_rejected_until
    }

    pub(in crate::session::turn_loop) fn reject_reasoning_until(&self, leaf: Option<EntryOrdinal>) {
        self.lock().reasoning_rejected_until = leaf;
    }

    fn lock(&self) -> MutexGuard<'_, CacheInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
