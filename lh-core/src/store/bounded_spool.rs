use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use rust_i18n::t;

use super::strings::SPOOL_BYTES_LEFT_OUT;

pub const MAX_BASH_SPOOL_BYTES: u64 = 256 * 1024 * 1024;
const BASH_ROLLING_TAIL_BYTES: usize = 1024 * 1024;
pub(crate) const DEFAULT_EXTERNAL_SPOOL_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_EXTERNAL_SPOOL_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TOOL_REPORT_SPOOL_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpoolCap {
    pub file_bytes: u64,
    pub retain_tail_bytes: usize,
}

impl SpoolCap {
    pub const fn bash() -> Self {
        Self {
            file_bytes: MAX_BASH_SPOOL_BYTES,
            retain_tail_bytes: BASH_ROLLING_TAIL_BYTES,
        }
    }

    pub fn external(limit_bytes: u64) -> Self {
        Self {
            file_bytes: limit_bytes.clamp(1, MAX_EXTERNAL_SPOOL_BYTES),
            retain_tail_bytes: 0,
        }
    }

    pub const fn external_default() -> Self {
        Self {
            file_bytes: DEFAULT_EXTERNAL_SPOOL_BYTES,
            retain_tail_bytes: 0,
        }
    }

    pub const fn tool_report() -> Self {
        Self {
            file_bytes: MAX_TOOL_REPORT_SPOOL_BYTES,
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
    file: File,
    cap: SpoolCap,
    bytes_written: u64,
    total_observed: u64,
    truncated: bool,
    end_written: bool,
    tail_ring: VecDeque<u8>,
}

impl BoundedSpool {
    pub fn create(file_path: &Path, cap: SpoolCap) -> io::Result<Self> {
        if let Some(parent) = file_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        Ok(Self {
            file: File::create(file_path)?,
            cap,
            bytes_written: 0,
            total_observed: 0,
            truncated: false,
            end_written: false,
            tail_ring: VecDeque::new(),
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.total_observed = self.total_observed.saturating_add(bytes.len() as u64);
        let remaining = if self.truncated {
            0
        } else {
            self.cap.file_bytes.saturating_sub(self.bytes_written)
        };
        let to_write = (bytes.len() as u64).min(remaining) as usize;
        let (kept, left_out) = bytes.split_at(to_write);
        self.file.write_all(kept)?;
        self.bytes_written += to_write as u64;
        if !left_out.is_empty() {
            self.truncated = true;
            self.push_tail(left_out);
        }
        Ok(())
    }

    pub fn finalize(&mut self) -> io::Result<()> {
        if self.truncated && !self.end_written {
            self.write_end()?;
        }
        self.file.flush()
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

    fn write_end(&mut self) -> io::Result<()> {
        let left_out = self
            .total_observed
            .saturating_sub(self.bytes_written)
            .saturating_sub(self.tail_ring.len() as u64);
        let mut end = Vec::with_capacity(self.tail_ring.len());
        if left_out > 0 {
            let marker = t!(SPOOL_BYTES_LEFT_OUT, count = left_out);
            end.extend(format!("\n{marker}\n").into_bytes());
        }
        end.extend(self.tail_ring.drain(..));
        self.file.write_all(&end)?;
        self.bytes_written += end.len() as u64;
        self.end_written = true;
        Ok(())
    }
}

impl Drop for BoundedSpool {
    fn drop(&mut self) {
        let _ = self.finalize();
    }
}

pub(crate) fn write_bounded_file(
    path: &Path,
    bytes: &[u8],
    cap: SpoolCap,
) -> io::Result<BoundedWriteSummary> {
    let file_name = path.file_name().map_or_else(
        || "spool".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let suffix = uuid::Uuid::new_v4().simple();
    let temp_path = path.with_file_name(format!(".{file_name}.lh-tmp-{suffix}"));
    let result = (|| {
        let mut spool = BoundedSpool::create(&temp_path, cap)?;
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
