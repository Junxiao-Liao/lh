use std::{
    collections::HashSet,
    error::Error,
    fmt,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

use fs4::fs_std::FileExt;
use rust_i18n::t;
use tokio::sync::Notify;

static OWNED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static RELEASE_NOTIFY: LazyLock<Notify> = LazyLock::new(Notify::new);

#[derive(Debug)]
pub enum SessionOwnershipError {
    InProcess {
        lock_file: PathBuf,
    },
    AnotherProcess {
        lock_file: PathBuf,
    },
    Io {
        lock_file: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for SessionOwnershipError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InProcess { lock_file } => write!(
                formatter,
                "{}",
                t!("turn_loop.busy", lock_file = lock_file.display())
            ),
            Self::AnotherProcess { lock_file } => write!(
                formatter,
                "{}",
                t!(
                    "turn_loop.session_locked_by_another_process",
                    lock_file = lock_file.display()
                )
            ),
            Self::Io { lock_file, source } => write!(
                formatter,
                "{}",
                t!(
                    "turn_loop.session_lock_io",
                    lock_file = lock_file.display(),
                    source = source
                )
            ),
        }
    }
}

impl Error for SessionOwnershipError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InProcess { .. } | Self::AnotherProcess { .. } => None,
        }
    }
}

pub struct SessionOwnership {
    database: PathBuf,
    lock_file: PathBuf,
    file: Option<File>,
}

impl SessionOwnership {
    pub fn acquire(database: PathBuf) -> Result<Arc<Self>, SessionOwnershipError> {
        let canonical = canonical_database_path(&database);
        let lock_file = ownership_lock_path(&canonical);
        if let Some(parent) = canonical.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| SessionOwnershipError::Io {
                lock_file: lock_file.clone(),
                source,
            })?;
        }
        {
            let mut owned = registry();
            if !owned.insert(canonical.clone()) {
                return Err(SessionOwnershipError::InProcess { lock_file });
            }
        }
        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_file)
        {
            Ok(file) => file,
            Err(source) => {
                release_in_process(&canonical);
                return Err(SessionOwnershipError::Io { lock_file, source });
            }
        };
        match file.try_lock_exclusive() {
            Ok(true) => Ok(Arc::new(Self {
                database: canonical,
                lock_file,
                file: Some(file),
            })),
            Ok(false) => {
                release_in_process(&canonical);
                Err(SessionOwnershipError::AnotherProcess { lock_file })
            }
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || matches!(error.raw_os_error(), Some(32 | 33)) =>
            {
                release_in_process(&canonical);
                Err(SessionOwnershipError::AnotherProcess { lock_file })
            }
            Err(source) => {
                release_in_process(&canonical);
                Err(SessionOwnershipError::Io { lock_file, source })
            }
        }
    }
}

impl Drop for SessionOwnership {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_file);
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
        release_in_process(&self.database);
    }
}

pub(crate) async fn wait_released(database: PathBuf) {
    let canonical = canonical_database_path(&database);
    loop {
        let notified = RELEASE_NOTIFY.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !registry().contains(&canonical) {
            return;
        }
        notified.await;
    }
}

fn canonical_database_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = dunce::canonicalize(path) {
        return canonical;
    }
    if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name())
        && !parent.as_os_str().is_empty()
        && let Ok(canonical_parent) = dunce::canonicalize(parent)
    {
        return canonical_parent.join(file_name);
    }
    path.to_path_buf()
}

fn ownership_lock_path(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

fn release_in_process(database: &Path) {
    registry().remove(database);
    RELEASE_NOTIFY.notify_waiters();
}

fn registry() -> MutexGuard<'static, HashSet<PathBuf>> {
    match OWNED.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
