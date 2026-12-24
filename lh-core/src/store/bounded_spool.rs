use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use rust_i18n::t;

use super::strings::SPOOL_TRUNCATED_MARKER;

pub const MAX_BASH_SPOOL_BYTES: u64 = 16 * 1024 * 1024;
pub const BASH_ROLLING_TAIL_BYTES: usize = 64 * 1024;
pub const DEFAULT_EXTERNAL_SPOOL_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_EXTERNAL_SPOOL_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_TOOL_REPORT_SPOOL_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_PASSAGE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_RUN_PASSAGES_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_SESSION_SPOOL_BYTES: u64 = 64 * 1024 * 1024;

const BUDGET_CHECK_INTERVAL_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpoolCap {
    pub file_bytes: u64,
    pub directory_bytes: u64,
    pub retain_tail_bytes: usize,
}

impl SpoolCap {
    pub const fn bash() -> Self {
        Self {
            file_bytes: MAX_BASH_SPOOL_BYTES,
            directory_bytes: MAX_SESSION_SPOOL_BYTES,
            retain_tail_bytes: BASH_ROLLING_TAIL_BYTES,
        }
    }

    pub fn external(limit_bytes: u64) -> Self {
        Self {
            file_bytes: limit_bytes.clamp(1, MAX_EXTERNAL_SPOOL_BYTES),
            directory_bytes: MAX_SESSION_SPOOL_BYTES,
            retain_tail_bytes: 0,
        }
    }

    pub const fn external_default() -> Self {
        Self {
            file_bytes: DEFAULT_EXTERNAL_SPOOL_BYTES,
            directory_bytes: MAX_SESSION_SPOOL_BYTES,
            retain_tail_bytes: 0,
        }
    }

    pub const fn tool_report() -> Self {
        Self {
            file_bytes: MAX_TOOL_REPORT_SPOOL_BYTES,
            directory_bytes: MAX_SESSION_SPOOL_BYTES,
            retain_tail_bytes: 0,
        }
    }

    pub const fn passage() -> Self {
        Self {
            file_bytes: MAX_PASSAGE_BYTES,
            directory_bytes: MAX_RUN_PASSAGES_BYTES,
            retain_tail_bytes: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundedWriteSummary {
    pub bytes_written: u64,
    pub total_observed: u64,
    pub truncated: bool,
}

pub struct BoundedSpool {
    path: PathBuf,
    file: Option<File>,
    cap: SpoolCap,
    bytes_written: u64,
    total_observed: u64,
    truncated: bool,
    marker_written: bool,
    tail_ring: VecDeque<u8>,
    bytes_since_budget_check: u64,
}

impl BoundedSpool {
    pub fn create(path: &Path, cap: SpoolCap) -> io::Result<Self> {
        Self::create_with_reserve(path, cap, 0, path)
    }

    fn create_with_reserve(
        file_path: &Path,
        cap: SpoolCap,
        reserve_bytes: u64,
        budget_exclude: &Path,
    ) -> io::Result<Self> {
        if let Some(parent) = file_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
            let _ = enforce_directory_budget(
                parent,
                cap.directory_bytes,
                reserve_bytes,
                Some(budget_exclude),
            );
        }
        let file = File::create(file_path)?;
        Ok(Self {
            path: file_path.to_path_buf(),
            file: Some(file),
            cap,
            bytes_written: 0,
            total_observed: 0,
            truncated: false,
            marker_written: false,
            tail_ring: VecDeque::new(),
            bytes_since_budget_check: 0,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.total_observed = self.total_observed.saturating_add(bytes.len() as u64);
        if self.truncated {
            self.push_tail(bytes);
            return Ok(());
        }
        let remaining = self.cap.file_bytes.saturating_sub(self.bytes_written);
        let to_write = (bytes.len() as u64).min(remaining) as usize;
        if to_write > 0 {
            self.maybe_enforce_streaming_budget(to_write as u64);
            if let Some(file) = self.file.as_mut()
                && let Some(chunk) = bytes.get(..to_write)
            {
                file.write_all(chunk)?;
            }
            self.bytes_written = self.bytes_written.saturating_add(to_write as u64);
            self.bytes_since_budget_check = self
                .bytes_since_budget_check
                .saturating_add(to_write as u64);
        }
        if let Some(tail) = bytes.get(to_write..)
            && !tail.is_empty()
        {
            self.truncated = true;
            self.push_tail(tail);
        }
        Ok(())
    }

    pub fn finalize(&mut self) -> io::Result<()> {
        if self.truncated && !self.marker_written {
            self.write_marker()?;
        } else if let Some(file) = self.file.as_mut() {
            file.flush()?;
        }
        Ok(())
    }

    pub fn byte_count(&self) -> u64 {
        self.bytes_written
    }

    pub fn total_observed(&self) -> u64 {
        self.total_observed
    }

    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    pub fn tail_bytes(&self) -> Vec<u8> {
        self.tail_ring.iter().copied().collect()
    }

    fn push_tail(&mut self, bytes: &[u8]) {
        let limit = self.cap.retain_tail_bytes;
        if limit == 0 || bytes.is_empty() {
            return;
        }
        if bytes.len() >= limit {
            self.tail_ring.clear();
            let start = bytes.len() - limit;
            if let Some(slice) = bytes.get(start..) {
                self.tail_ring.extend(slice);
            }
            return;
        }
        let overflow = self
            .tail_ring
            .len()
            .saturating_add(bytes.len())
            .saturating_sub(limit);
        if overflow > 0 {
            let drain = overflow.min(self.tail_ring.len());
            self.tail_ring.drain(0..drain);
        }
        self.tail_ring.extend(bytes);
    }

    fn maybe_enforce_streaming_budget(&mut self, incoming: u64) {
        if self.bytes_since_budget_check < BUDGET_CHECK_INTERVAL_BYTES {
            return;
        }
        self.bytes_since_budget_check = 0;
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = enforce_directory_budget(
                parent,
                self.cap.directory_bytes,
                incoming,
                Some(&self.path),
            );
        }
    }

    fn write_marker(&mut self) -> io::Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        let limit_label = format_limit_label(self.cap.file_bytes);
        let core = t!(
            SPOOL_TRUNCATED_MARKER,
            limit = limit_label.as_str(),
            total = self.total_observed.to_string()
        )
        .to_string();
        let marker = if self.bytes_written > 0 {
            format!("\n{core}\n")
        } else {
            format!("{core}\n")
        };
        let marker_bytes = marker.as_bytes();
        let cap_usize = usize::try_from(self.cap.file_bytes).unwrap_or(usize::MAX);
        let written_slice = marker_bytes.get(..cap_usize).unwrap_or(marker_bytes);
        let marker_len = written_slice.len() as u64;
        let max_offset = self.cap.file_bytes.saturating_sub(marker_len);
        let target_offset = self.bytes_written.min(max_offset);
        file.seek(SeekFrom::Start(target_offset))?;
        file.write_all(written_slice)?;
        let final_len = target_offset.saturating_add(marker_len);
        file.set_len(final_len)?;
        file.flush()?;
        self.bytes_written = final_len;
        self.marker_written = true;
        Ok(())
    }
}

impl Drop for BoundedSpool {
    fn drop(&mut self) {
        if self.truncated && !self.marker_written {
            let _ = self.write_marker();
        } else if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
    }
}

pub fn write_bounded_file(
    path: &Path,
    bytes: &[u8],
    cap: SpoolCap,
) -> io::Result<BoundedWriteSummary> {
    let reserve = (bytes.len() as u64).min(cap.file_bytes);
    let file_name = path.file_name().map_or_else(
        || "spool".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let suffix = uuid::Uuid::new_v4().simple();
    let temp_path = path.with_file_name(format!(".{file_name}.lh-tmp-{suffix}"));
    let result = (|| {
        let mut spool = BoundedSpool::create_with_reserve(&temp_path, cap, reserve, path)?;
        spool.write(bytes)?;
        spool.finalize()?;
        let summary = BoundedWriteSummary {
            bytes_written: spool.byte_count(),
            total_observed: spool.total_observed(),
            truncated: spool.is_truncated(),
        };
        drop(spool);
        fs::rename(&temp_path, path)?;
        Ok(summary)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

pub fn enforce_directory_budget(
    dir: &Path,
    max_total_bytes: u64,
    incoming_bytes: u64,
    exclude: Option<&Path>,
) -> io::Result<u64> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let entry_path = entry.path();
        if exclude.is_some_and(|skip| skip == entry_path.as_path()) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let len = metadata.len();
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total = total.saturating_add(len);
        files.push((entry_path, len, modified));
    }
    if total.saturating_add(incoming_bytes) <= max_total_bytes {
        return Ok(0);
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    let mut evicted: u64 = 0;
    for (path, len, _) in files {
        if total.saturating_add(incoming_bytes) <= max_total_bytes {
            break;
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                total = total.saturating_sub(len);
                evicted = evicted.saturating_add(len);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                total = total.saturating_sub(len);
            }
            Err(_) => {}
        }
    }
    Ok(evicted)
}

fn format_limit_label(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const KIB: u64 = 1024;
    if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else if bytes >= KIB && bytes.is_multiple_of(KIB) {
        format!("{} KiB", bytes / KIB)
    } else {
        format!("{bytes} B")
    }
}
