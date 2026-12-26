use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::project_state::{StagingDirectory, current_user_state_roots, database_write_ahead_log};

use super::{
    DatabaseError,
    connect::{connect, connect_once, create_parent, failure},
    error::is_busy,
    lease::LeaseMode,
    strings::OPERATION_OPEN,
};

const COPY_ATTEMPTS: usize = 40;
const PAUSE_BETWEEN_COPIES: Duration = Duration::from_millis(25);
const WRITE_AHEAD_LOG_HEADER_BYTES: u64 = 32;

pub(crate) struct ReadableDatabase {
    pub(crate) db: toasty::Db,
    pub(crate) copy: Option<StagingDirectory>,
}

pub(crate) async fn connect_for_reading(
    path: &Path,
    models: toasty::ModelSet,
) -> Result<ReadableDatabase, DatabaseError> {
    if LeaseMode::current() == LeaseMode::MultiprocessWal {
        let db = connect(path, models).await?;
        return Ok(ReadableDatabase { db, copy: None });
    }
    create_parent(path)?;
    match connect_once(path, models.clone()).await {
        Ok(db) => Ok(ReadableDatabase { db, copy: None }),
        Err(error) if is_busy(&error) => {
            let (copy, copied_database) = copy_to_private_directory(path).await?;
            let db = connect(&copied_database, models).await?;
            Ok(ReadableDatabase {
                db,
                copy: Some(copy),
            })
        }
        Err(error) => Err(failure::<DatabaseError>(
            path,
            rust_i18n::t!(OPERATION_OPEN),
        )(error)),
    }
}

async fn copy_to_private_directory(
    database: &Path,
) -> Result<(StagingDirectory, PathBuf), DatabaseError> {
    let busy = || DatabaseError::Busy {
        path: database.to_path_buf(),
    };
    let directory =
        StagingDirectory::create(&current_user_state_roots().staging_dir()).map_err(|_| busy())?;
    let copy = directory
        .path()
        .join(database.file_name().ok_or_else(busy)?);
    copy_database_in_use(database, &copy)
        .await
        .map_err(|_| busy())?;
    Ok((directory, copy))
}

pub async fn copy_database_in_use(database: &Path, copy: &Path) -> io::Result<()> {
    for _ in 0..COPY_ATTEMPTS {
        let (from, to) = (database.to_path_buf(), copy.to_path_buf());
        if tokio::task::spawn_blocking(move || copy_unless_changed(&from, &to)).await?? {
            return Ok(());
        }
        tokio::time::sleep(PAUSE_BETWEEN_COPIES).await;
    }
    Err(io::ErrorKind::ResourceBusy.into())
}

fn copy_unless_changed(database: &Path, copy: &Path) -> io::Result<bool> {
    let log = database_write_ahead_log(database);
    let copied_log = database_write_ahead_log(copy);
    let header = log_header(&log)?;
    let database_bytes = database.metadata()?.len();
    fs::copy(database, copy)?;
    if log.is_file() {
        fs::copy(&log, &copied_log)?;
    }
    Ok(log_header(&copied_log)? == header && database.metadata()?.len() == database_bytes)
}

fn log_header(log: &Path) -> io::Result<Vec<u8>> {
    let mut header = Vec::new();
    if log.is_file() {
        File::open(log)?
            .take(WRITE_AHEAD_LOG_HEADER_BYTES)
            .read_to_end(&mut header)?;
    }
    Ok(header)
}
