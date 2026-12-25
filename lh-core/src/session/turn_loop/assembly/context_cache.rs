use std::sync::{Arc, Mutex, MutexGuard};

use crate::{
    entry_tree::{EntryOrdinal, MessageEntry},
    project_memory::MemoryIndex,
};

struct CachedEntries {
    leaf: EntryOrdinal,
    entries: Arc<Vec<MessageEntry>>,
}

#[derive(Default)]
struct CacheInner {
    entries: Option<CachedEntries>,
    memory: Option<MemoryIndex>,
    skills_section: Option<Option<String>>,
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

    pub(in crate::session::turn_loop) fn invalidate_memory(&self) {
        self.lock().memory = None;
    }

    pub(in crate::session::turn_loop) fn invalidate_prefix(&self) {
        let mut inner = self.lock();
        inner.memory = None;
        inner.skills_section = None;
    }

    pub(super) fn get_memory(&self) -> Option<MemoryIndex> {
        self.lock().memory.clone()
    }

    pub(super) fn set_memory(&self, memory: MemoryIndex) {
        self.lock().memory = Some(memory);
    }

    pub(super) fn get_skills_section(&self) -> Option<Option<String>> {
        self.lock().skills_section.clone()
    }

    pub(super) fn set_skills_section(&self, section: Option<String>) {
        self.lock().skills_section = Some(section);
    }

    fn lock(&self) -> MutexGuard<'_, CacheInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
