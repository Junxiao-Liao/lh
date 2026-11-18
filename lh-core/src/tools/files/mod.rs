mod diff;
mod full_reads;
mod kind;
mod reading;
mod revision;
mod strings;
mod text;
mod write_locks;
mod writing;

pub use diff::{LineRun, line_runs, unified_diff};
pub use full_reads::FullReads;
pub use kind::{FileKind, ImageFormat, sniff};
pub use reading::{MAX_FILE_BYTES, ReadFailure, read_bytes};
pub use revision::revision;
pub use text::{FileText, Newline, encode, lines, normalize};
pub use write_locks::PathWriteLocks;
pub use writing::write_atomic;
